//! SIM001 flight simulator.
//!
//!   cargo run --release --bin sim001                 rasterized lighting with shadow maps, built-in flight modes
//!   cargo run --release --bin sim001 -- --raytrace   ray-traced lighting (Bevy Solari)
//!   cargo run --release --bin sim001 -- --ardupilot  physics backend for ArduPilot SITL (JSON, UDP 9002)
//!   cargo run --release --bin sim001 -- --selftest   headless flight-model checks
//!   cargo run --release -- --export-map assets/maps/valley [--if-changed]   map + heights for the ground station
//!   cargo run --release --bin sim001 -- --ardupilot --feed  also stream the sensor camera (TCP 5600)
//!   --battlefield                               serve the ground station's battlefield: the 3D picture of the field
//!                                               from its camera (TCP 5620, see visualization_battlefield)
//!   --window-rect x,y,w,h [--title-bar N]       window frame in points (set by `sim001_gcs --station`)
//!   --frameless                                 transparent title bar, no title or buttons
//!   --test-radio                                a TX15 stand-in that the ground station's tests move
//!   --flight-computer tcp:PORT|DEVICE [--autopilot ADDR] [--tx15-screen FILE] [--mavlink-rate BYTES/S]
//!                                               a flight computer between the TX15 (on a UART, in CRSF) and ArduPilot
//!   --radio PORT [--radio-uart tcp:HOST:PORT] [--radio-upstream ADDR] [--radio-rate B] [--home LAT,LON,ALT]
//!                                               the TX15 stand-in: the station connects to PORT, and gets the
//!                                               autopilot's MAVLink (at ADDR, default 127.0.0.1:5760) through a
//!                                               telemetry link, with the other planes the pilot's radios hear
//!   --fullscreen                                start borderless full-screen (F11 toggles); macOS Game Mode needs it
//!   --aircraft ID                               which plane to fly (default t1s-ranger)
//!   --map NAME                                  fly a real place from maps/NAME (see domains/visualization/mapbuild)
//!   --scene valley|winter|clubhouse             the Alpine Valley (with its ski village) in summer or in winter;
//!                                               clubhouse: in winter, and a whoop or a Seeker 3 on Betaflight
//!                                               starts indoors
//!   --direct                                    with --ardupilot: start with the sticks flying (J toggles);
//!                                              the whoop: the sim's own small Betaflight, not the real one
//!   --expect [suite] [--docs dir]               run the acceptance tests in expectations/ (and write the docs)
//!   --ap-port PORT                              with --ardupilot: the SITL's JSON physics port (default 9002)
//!   --feed-size WxH                             with --feed: the sensor camera's picture (default 320x240)
//!   --mute                                      start with the sound off (O switches it)
//!   --shots [dir]                               take the scripted screenshots (into dir)
//!   --calibrate                                 start with the controller calibration open
//!   --debug-input                               log every gamepad event
//!   --exit-with-parent                          quit when the program that started the sim ends
//!   -h, --help                                  this

// Bevy systems take many parameters and nested queries.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

mod acceptance;
// The 3D view is the visualization domain's engine; the sim is one of its sources.
use visualization_engine::{camera, clubhouse, loading, mapgen, mesh_util, model, surface, terrain, theme};
mod ardupilot;
mod betaflight;
mod betaflight_sitl;
mod coach;
mod feed;
mod flight_computer;
mod games;
mod hud;
mod input;
mod osd;
mod overlay;
mod pad_overlay;
mod placement;
mod places;
mod power;
mod radio;
mod radio_overlay;
mod replay;
mod script;
mod selftest;
mod sim;
mod sitl;
mod sound;
mod stunts;
mod takeoff;
mod takeoff_panel;
mod test_radio;

use bevy::prelude::*;
use bevy::window::{PresentMode, WindowLevel, WindowResolution};
use input::{Action, PilotInput};
use sim::SimCore;
use std::sync::{Arc, Mutex};
use visualization_engine::{EnginePlugin, EngineSet, Obstacles, Pose, Scene, ViewInput, Wind};

/// Physics step for standalone mode (ArduPilot mode is paced by SITL's frame rate).
const PHYSICS_DT: f32 = 1.0 / 600.0;

#[derive(Resource, Clone)]
pub struct SharedSim(pub Arc<Mutex<SimCore>>);

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimSet {
    Input,
    Logic,
    Visual,
}

fn main() {
    suite_budget::begin();
    install_controller_mappings();
    let args = cli::args(&cli::doc(include_str!("main.rs")));
    let flag = |f: &str| args.iter().any(|a| a == f);
    if flag("--selftest") {
        selftest::run_all();
        return;
    }
    if let Some(dir) = args
        .iter()
        .position(|a| a == "--export-map")
        .map(|i| args.get(i + 1).map_or("assets/maps/valley", |s| s.as_str()))
    {
        mapgen::export(dir, flag("--if-changed"));
        return;
    }
    // Which plane to fly: `--aircraft ID` (see simulation_aircraft).
    let aircraft = match args.iter().position(|a| a == "--aircraft").and_then(|i| args.get(i + 1)) {
        // The sim's own acceptance tests are about the plain T1-S, which the keyboard flies.
        None if flag("--expect") => simulation_aircraft::find("t1s-ranger").unwrap(),
        None => simulation_aircraft::default(),
        Some(id) => simulation_aircraft::find(id.as_str()).unwrap_or_else(|| {
            eprintln!("--aircraft {id}: no such plane. Available: {}", simulation_aircraft::ids().join(", "));
            std::process::exit(1);
        }),
    };
    println!("aircraft: {}", aircraft.title);
    let mut params = (aircraft.params)();
    // Which version of the Alpine Valley: chosen before anything asks about the ground.
    if let Some(name) = args.iter().position(|a| a == "--scene").and_then(|i| args.get(i + 1)) {
        let Some(mut e) = visualization_engine::environment::Environment::named(name) else {
            eprintln!("--scene {name}: one of {}", visualization_engine::environment::Environment::NAMES.join(", "));
            std::process::exit(2);
        };
        // Only a small quadcopter flies indoors: the others start at the pilot box.
        if e.indoors && params.betaflight.is_none() {
            println!("--scene {name}: the {} starts outdoors, at the pilot box", aircraft.title);
            e.indoors = false;
        }
        visualization_engine::environment::set_environment(e).expect("the scene is chosen once");
    }
    // A real place, from a map pack: must be loaded before anything asks about the ground.
    if let Some(name) = args.iter().position(|a| a == "--map").and_then(|i| args.get(i + 1)) {
        let maps = sitl::resource_root().join("maps");
        if let Err(e) = terrain::load_site(&maps, name) {
            eprintln!(
                "--map {name}: {e}\nThe launcher downloads it when you pick the place, or: cargo run --release -p visualization_mapbuild -- {name}"
            );
            std::process::exit(1);
        }
        let r = terrain::real().unwrap();
        println!(
            "map: {} (home {:.6}, {:.6}, {:.1} m AMSL, {} trees, {} buildings)",
            r.meta.title,
            r.meta.home_lat,
            r.meta.home_lon,
            r.meta.home_alt,
            r.trees.len(),
            r.buildings.len()
        );
    }
    // Flown from the sticks (--direct), a plane that starts on the ground is thrown, as the plain T1-S is.
    if flag("--direct") && params.flight_controller {
        params.start = simulation_aircraft::StartStyle::Hand;
    }
    let ap_port: u16 = args
        .iter()
        .position(|a| a == "--ap-port")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
        .unwrap_or(9002);
    // A plane with a flight controller is flown by ArduPilot. With no `--ardupilot` (a SITL that
    // somebody else runs: the station, ardupilot/run_sitl.sh) the sim starts one for itself.
    let mut ap_enabled = flag("--ardupilot");
    if ap_enabled && !params.flight_controller {
        eprintln!(
            "--ardupilot: the {} has no flight controller that runs ArduPilot, so it has nothing to fly",
            aircraft.title
        );
        std::process::exit(1);
    }
    let root_buf = sitl::resource_root();
    let root = root_buf.as_path();
    // The acceptance tests ask for ArduPilot as a service (see `acceptance`): the harness starts and stops
    // it, the sim only connects, as it does to a SITL that somebody else runs.
    let services = std::sync::Mutex::new(expectation_harness::service::Services::new());
    let mut ap_by_service = false;
    if flag("--expect") && params.flight_controller && !ap_enabled {
        ap_enabled = true;
        ap_by_service = true;
        services.lock().unwrap().add(simulation_sitl::service::ardupilot(
            root,
            aircraft.id,
            &sitl::data_dir(root).join("logs/sitl"),
        ));
    }
    let own_sitl = if params.flight_controller && !ap_enabled {
        let plan = sitl::plan(root, aircraft.id, sitl::native_binary(root).exists(), sitl::docker_image_exists());
        match sitl::start(root, plan) {
            Ok(running) => {
                ap_enabled = true;
                sitl::keep(running);
                true
            }
            Err(why) => {
                eprintln!("the {}: {why}", aircraft.title);
                std::process::exit(1);
            }
        }
    } else {
        false
    };
    let direct = flag("--direct");
    let raytracing = flag("--raytrace");

    // Trees/obstacles are generated with the rest of the world on the loading screen.
    let core = Arc::new(Mutex::new(SimCore::new(params.clone(), vec![], ap_enabled, ap_port)));
    // The places that start the games are for a pilot: not in the scripted pictures, nor for a plane that a
    // ground station flies (it could fly into one).
    core.lock().unwrap().domain.places_on = !flag("--shots") && !flag("--ardupilot");
    if ap_enabled {
        core.lock().unwrap().domain.direct = direct;
        ardupilot::spawn_bridge(core.clone(), ap_port, ardupilot::Plane::Yours);
        if own_sitl || ap_by_service {
            sitl::watch_heartbeat(core.clone());
        }
        // Each computer pilot's plane has an autopilot of its own (SITL instances 1 to 3).
        for i in 0..recreation_games::PILOTS.len() {
            let plane = ardupilot::Plane::Opponent(i);
            ardupilot::spawn_bridge(core.clone(), ardupilot::port_for(ap_port, plane), plane);
        }
    }

    // The whoop flies on the real Betaflight, if it is built. The tests and `--direct` keep the sim's
    // own small one, which runs in the sim's time.
    let betaflight_build = betaflight_sitl::binary(root);
    if let Some(bf) = params.betaflight.filter(|_| !direct && !flag("--expect")) {
        let data = sitl::data_dir(root);
        let settings = betaflight_sitl::settings_of(bf.name, root, &data);
        let title = aircraft.title;
        if !betaflight_build.exists() {
            println!(
                "the {title} flies on the sim's own small Betaflight; betaflight/build_native.sh builds the real one"
            );
        } else {
            match betaflight_sitl::start(&betaflight_build, &betaflight_sitl::folder(bf.name, &data), &settings) {
                Ok(running) => betaflight_sitl::fly(core.clone(), running),
                Err(why) => eprintln!("{why}. The {title} flies on the sim's own small Betaflight."),
            }
        }
    }

    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let feed = flag("--feed").then(|| feed::FeedConfig {
        port: arg("--feed").and_then(|p| p.parse().ok()).unwrap_or(teleoperation_shared::feed::DEFAULT_PORT),
        size: arg("--feed-size")
            .and_then(|s| s.split_once('x'))
            .and_then(|(w, h)| Some(UVec2::new(w.parse().ok()?, h.parse().ok()?)))
            .unwrap_or(UVec2::new(320, 240)),
    });
    let window_rect = arg("--window-rect").and_then(|s| teleoperation_shared::layout::Rect::parse(s));
    let frameless = flag("--frameless");
    // A frameless window's content fills its frame; otherwise allow for the title bar.
    let title_bar: f32 = if frameless { 0.0 } else { arg("--title-bar").and_then(|s| s.parse().ok()).unwrap_or(28.0) };
    if flag("--exit-with-parent") {
        placement::exit_with_parent();
    }

    // `--expect [suite]` runs the suite (default expectations/); `--docs [dir]` writes the docs.
    let value = |name: &str| arg(name).filter(|v| !v.starts_with("--")).cloned();
    let expect = flag("--expect").then(|| {
        value("--expect")
            .map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("expectations"), Into::into)
    });
    let docs = flag("--docs").then(|| value("--docs").unwrap_or_else(|| "docs".into()).into());
    let shots = flag("--shots") || expect.is_some();
    // No sleep while the sim runs (and the OS's gaming mode, where it can be asked for).
    let _awake = power::keep_awake("SIM001 is running");
    let mut app = App::new();
    app.add_plugins(bevy::diagnostic::FrameTimeDiagnosticsPlugin::default());
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            // Keep the window visible during scripted captures (occluded windows aren't presented).
            window_level: if shots { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal },
            title: format!("SIM001 - {}", terrain::site_title()),
            resolution: WindowResolution::new(1600, 900),
            present_mode: PresentMode::AutoVsync,
            mode: if flag("--fullscreen") {
                bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Current)
            } else {
                bevy::window::WindowMode::Windowed
            },
            // --frameless (set by the ground station): the view runs under a transparent title
            // bar with no title or buttons, like the station's other panes.
            titlebar_transparent: frameless,
            fullsize_content_view: frameless,
            titlebar_show_title: !frameless,
            titlebar_show_buttons: !frameless,
            ..default()
        }),
        ..default()
    }));
    // Your plane in orange, and the computer pilots' planes in their own colours, for the games.
    let mut liveries = vec![Color::srgb(1.0, 0.36, 0.05)];
    liveries.extend(recreation_games::PILOTS.iter().map(|(_, _, [r, g, b])| Color::linear_rgb(*r, *g, *b)));
    // The tests take their pictures of the UI drawn offscreen, so they do not need the window on screen.
    if expect.is_some() {
        app.insert_resource(visualization_engine::camera::UiOffscreen(UVec2::new(1600, 900)));
    }
    app.add_plugins(EnginePlugin { raytracing, title: aircraft.title.into(), liveries, tips: TIPS.to_vec() });
    // (Pictures and tests need no sound, and nobody wants to hear them.)
    app.add_plugins(visualization_sound::SoundPlugin {
        mute: flag("--mute"),
        silent: shots,
        own: Some(visualization_sound::Props::of(&params)),
    });
    app.insert_resource(SharedSim(core.clone()))
        .init_resource::<hud::HudState>()
        .init_resource::<pad_overlay::PadOverlayState>()
        .init_resource::<radio_overlay::RadioOverlayState>()
        .insert_resource(visualization_pads::GcPads::new(flag("--debug-input")))
        .configure_sets(Update, (SimSet::Input, SimSet::Logic, EngineSet::Draw, SimSet::Visual).chain())
        .configure_sets(Update, input::InputSet.in_set(SimSet::Input))
        .add_plugins(input::InputPlugin)
        .add_systems(Update, (quit_on_cmd_q, toggle_fullscreen))
        .add_systems(Startup, setup)
        .add_systems(Update, take_obstacles.run_if(resource_added::<Obstacles>))
        .add_systems(
            Update,
            (sim_update.run_if(in_state(loading::AppState::Running)), publish_scene, sound::sim_sounds)
                .chain()
                .in_set(SimSet::Logic),
        )
        .add_systems(
            Update,
            (
                hud::update_hud,
                pad_overlay::update_pad_overlay,
                radio_overlay::update_radio_overlay,
                takeoff_panel::update_takeoff_panel,
            )
                .chain()
                .in_set(SimSet::Visual),
        );
    games::plugin(&mut app);
    app.insert_resource(osd::Font::load(&sitl::data_dir(root)));
    app.add_plugins((overlay::plugin, osd::plugin));
    let home = arg("--home")
        .and_then(|s| {
            let v: Vec<f64> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (v.len() >= 2)
                .then(|| communication_traffic::Position::new(v[0], v[1], v.get(2).copied().unwrap_or(0.0) as f32))
        })
        // ardupilot/start.sh's default home.
        .unwrap_or(communication_traffic::Position::new(-35.363261, 149.165230, 584.0));
    let autopilot = arg("--autopilot").cloned().unwrap_or_else(|| "127.0.0.1:5760".into());
    // The flight computer: the TX15 on a UART instead of a USB controller, and the plane's
    // MAVLink carried on the same line.
    let mut ground_station_via_radio = None;
    if let Some(path) = arg("--tx15-screen") {
        flight_computer::set_screen_file(path.into());
    }
    if let Some(line) = arg("--flight-computer") {
        let cfg = flight_computer::Config {
            line: line.clone(),
            autopilot: autopilot.clone(),
            home,
            mavlink_rate: arg("--mavlink-rate").and_then(|r| r.parse().ok()),
        };
        match flight_computer::spawn(core.clone(), cfg) {
            Ok(addr) => ground_station_via_radio = addr,
            Err(e) => {
                eprintln!("--flight-computer {line}: {e}");
                std::process::exit(1);
            }
        }
    }
    if let Some(port) = arg("--radio").and_then(|p| p.parse::<u16>().ok()) {
        // With --radio-uart the TX15 stand-in is on the other end of the flight computer's line,
        // and the station only hears what comes down it.
        let upstream = match arg("--radio-uart") {
            Some(line) => match flight_computer::tx15(core.clone(), line) {
                Ok(addr) => addr.to_string(),
                Err(e) => {
                    eprintln!("--radio-uart {line}: {e}");
                    std::process::exit(1);
                }
            },
            // On a real TX15 (a serial device), the ground station is served through the radio.
            None => arg("--radio-upstream")
                .cloned()
                .or(ground_station_via_radio.map(|a| a.to_string()))
                .unwrap_or(autopilot),
        };
        radio::plugin(
            &mut app,
            radio::Config {
                port,
                upstream,
                home,
                rate: arg("--radio-rate").and_then(|r| r.parse().ok()).unwrap_or(10_000.0),
            },
        );
    }
    if let Some(cfg) = feed {
        feed::feed_plugin(&mut app, cfg, core.clone());
    }
    // The ground station's battlefield: the field from its camera, with the planes in it.
    if flag("--battlefield") {
        app.add_plugins(visualization_battlefield::BattlefieldPlugin {
            first_feed_port: teleoperation_shared::feed::DEFAULT_PORT,
            slots: 1,
            hide_vehicles: false,
            // The ground station's frame: metres from home, the pilot box.
            origin: {
                let p = terrain::pilot_pos();
                Vec3::new(p.x, terrain::ground_height(p.x, p.z), p.z)
            },
        });
    }
    if let Some(r) = window_rect {
        app.insert_resource(placement::WindowRect(r, title_bar)).add_systems(Update, placement::place_window);
    }
    if let Some(dir) = args.iter().position(|a| a == "--shots").and_then(|i| args.get(i + 1)) {
        std::fs::create_dir_all(dir).ok();
        app.insert_resource(script::ShotScript { dir: dir.clone(), t: 0.0, done: vec![] })
            .add_systems(
                Update,
                script::run_script
                    .after(SimSet::Input)
                    .before(SimSet::Logic)
                    .run_if(in_state(loading::AppState::Running)),
            )
            .add_systems(Update, script::log_state.after(SimSet::Visual))
            .add_systems(Update, script::shot_loading.run_if(in_state(loading::AppState::Loading)));
    }
    if flag("--test-radio") {
        app.add_plugins(test_radio::plugin);
    }
    if let Some(suite) = expect {
        acceptance::plugin(
            &mut app,
            suite,
            docs,
            &params,
            ap_enabled && !direct,
            aircraft.id,
            services.into_inner().unwrap(),
        );
    }
    let exit = app.run();
    sitl::stop();
    betaflight_sitl::stop();
    if matches!(exit, AppExit::Error(_)) {
        std::process::exit(1);
    }
}

fn setup(mut commands: Commands) {
    hud::spawn_hud(&mut commands);
    takeoff_panel::spawn_takeoff_panel(&mut commands);
    pad_overlay::spawn_pad_overlay(&mut commands);
    radio_overlay::spawn_radio_overlay(&mut commands);
}

/// The world's trees and buildings, once the engine has loaded them, are in the plane's way.
fn take_obstacles(obstacles: Res<Obstacles>, sim: Res<SharedSim>) {
    sim.0.lock().unwrap().set_obstacles(obstacles.0.clone());
}

fn pose(s: &simulation_physics::FlightState, whoop: bool) -> Pose {
    Pose {
        pos: s.pos,
        rot: s.rot,
        deflection: s.deflection.clone(),
        spool: s.spool.clone(),
        tilt: s.tilt.clone(),
        crashed: s.phase == simulation_physics::Phase::Crashed,
        whoop,
    }
}

/// The engine draws the sim: your plane, the computer pilots' while a game is on, and the wind.
/// The camera keys and the radio's knobs go to the view.
fn publish_scene(sim: Res<SharedSim>, input: Res<PilotInput>, mut scene: ResMut<Scene>, mut view: ResMut<ViewInput>) {
    let c = sim.0.lock().unwrap();
    for (i, slot) in scene.vehicles.iter_mut().enumerate() {
        *slot = match i {
            0 => Some(pose(&c.domain.state, c.params.whoop)),
            // With ArduPilot their planes are on the field between games too.
            i => match &c.domain.game {
                Some(g) => g.opponents.get(i - 1).map(|o| pose(&o.state, false)),
                None => c.domain.parked.get(i - 1).map(|s| pose(s, false)),
            },
        };
    }
    scene.wind = Wind {
        from_dir: c.domain.wind.from_dir,
        speed: c.domain.wind.speed,
        at_sock: c.wind_at(Vec3::new(18.0, 5.0, 6.0), c.domain.state.time),
    };
    view.cycle |= input.has(Action::Camera);
    view.toggle_auto_zoom |= input.has(Action::Zoom);
    view.view_knob = input.radio_view;
    view.zoom_knob = input.radio_zoom;
}

/// Cmd-Q (macOS) / Ctrl-Q elsewhere ends the sim.
/// F11 switches between a window and borderless full screen.
fn toggle_fullscreen(
    keys: Res<ButtonInput<KeyCode>>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    use bevy::window::{MonitorSelection, WindowMode};
    if !keys.just_pressed(KeyCode::F11) {
        return;
    }
    for mut w in &mut windows {
        w.mode = match w.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }
}

fn quit_on_cmd_q(keys: Res<ButtonInput<KeyCode>>, mut exit: MessageWriter<AppExit>) {
    let modifier =
        keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight, KeyCode::ControlLeft, KeyCode::ControlRight]);
    if modifier && keys.just_pressed(KeyCode::KeyQ) {
        exit.write(AppExit::Success);
    }
}

fn sim_update(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut input: ResMut<PilotInput>,
    sim: Res<SharedSim>,
    mut acc: Local<f32>,
    mut recorder: Local<Option<replay::Recorder>>,
    mut had_radio: Local<bool>,
    scale: Option<Res<acceptance::TimeScale>>,
) {
    let mut c = sim.0.lock().unwrap();
    // On its own, the sim records its run as it goes, to rewind (see `replay`). With ArduPilot
    // the physics run in its lockstep and the pilot's inputs go straight to the sim.
    let own_time = c.ap.enabled || c.whoop_link.is_some();
    let rec = if own_time { None } else { Some(recorder.get_or_insert_with(|| replay::Recorder::new(&c, PHYSICS_DT))) };
    let mut rec = rec;
    let mut put = |c: &mut sim::SimCore, i: replay::Input| match rec.as_deref_mut() {
        Some(r) => r.input(c, i),
        None => c.apply(&i),
    };
    let whoop = c.params.betaflight.is_some();
    // On its serial line the radio is the whoop's receiver, and no controller of the computer's.
    if whoop && let Some((sticks, aux)) = c.uart_rc.as_ref().and_then(betaflight::receive) {
        (input.sticks, input.radio_aux) = (sticks, Some(aux));
    }
    // The other planes, too. (A stand-in for the radio sends the sim's own sticks: those stay.)
    let on_line = c.uart_rc.filter(|_| !whoop && !c.uart_stand_in);
    let on_line = on_line.and_then(|rc| Some((rc, aviation_computer::plane_sticks(&rc)?)));
    if let Some((_, [roll, pitch, throttle, yaw])) = on_line {
        input.sticks = input::Sticks { roll, pitch, throttle, yaw };
    }
    // (A hook, the tests' stand-in pilot, holds the sticks itself.)
    if c.hook.is_none() && input.sticks != c.domain.sticks {
        put(&mut c, replay::Input::Sticks(input.sticks));
    }
    c.pilot_radio = input.profile == Some(input::Profile::Radio);
    c.radio_arm = input.radio_arm;
    c.radio_mode = input.radio_mode;
    if let Some((rc, _)) = on_line {
        // (ArduPilot's arm switch, RC5_OPTION 153, is on above 1800.)
        (c.pilot_radio, c.radio_arm) = (true, Some(rc[4] > 1800));
    }
    if whoop {
        if let Some(link) = &mut c.whoop_link {
            link.aux = input.radio_aux;
        }
        for i in betaflight::follow(&c, input.radio_aux, *had_radio) {
            put(&mut c, i);
        }
    }
    *had_radio = input.radio_aux.is_some();
    // With a radio its switches arm the whoop and pick the mode; without one, B and M do.
    let whoop_keys = whoop && input.radio_aux.is_none();

    // Down for good, the plane comes back by itself when the countdown on the HUD ends.
    if c.reset_countdown() == Some(0.0) {
        if whoop_keys {
            put(&mut c, replay::Input::ArmSwitch(false));
            put(&mut c, replay::Input::TurtleSwitch(false));
        }
        put(&mut c, replay::Input::AutoReset);
    }

    for a in input.actions.clone() {
        match a {
            Action::Launch => put(&mut c, replay::Input::Throw),
            Action::Race => put(&mut c, replay::Input::Game(recreation_games::Kind::Race)),
            Action::Tag => put(&mut c, replay::Input::Game(recreation_games::Kind::Tag)),
            Action::Tricks => put(&mut c, replay::Input::Tricks),
            Action::Places => {
                let on = !c.domain.places_on;
                put(&mut c, replay::Input::Places(on));
                input.notice = format!("Game places {}", if on { "shown" } else { "hidden" });
            }
            Action::Reset => {
                if whoop_keys {
                    put(&mut c, replay::Input::ArmSwitch(false));
                    put(&mut c, replay::Input::TurtleSwitch(false));
                }
                put(&mut c, replay::Input::Reset);
            }
            Action::Turtle if whoop_keys => {
                // On the ground it goes with a whoop that is disarmed: B arms it after that. In the
                // air the switch does nothing, and the whoop flies on.
                if c.domain.state.on_ground {
                    put(&mut c, replay::Input::ArmSwitch(false));
                }
                let on = !c.domain.turtle;
                put(&mut c, replay::Input::TurtleSwitch(on));
            }
            Action::ApArm if whoop_keys => {
                // B is a push button: a try that was refused starts again from off.
                // The real Betaflight sees the switch only as the channels go to it: one move a press.
                let linked = c.whoop_link.is_some();
                let on = if linked { !c.domain.arm_switch } else { !c.domain.armed };
                put(&mut c, replay::Input::ArmSwitch(false));
                if on {
                    put(&mut c, replay::Input::ArmSwitch(true));
                }
            }
            Action::Mode if whoop_keys => {
                let next = betaflight::next_mode(c.wanted_mode());
                put(&mut c, replay::Input::Mode(next));
            }
            Action::ApArm | Action::Mode | Action::Turtle if whoop => {
                input.notice = "The switches of the radio arm it, pick the mode and switch turtle mode".into();
            }
            // Self-levelling and rate hold are a flight controller's: a plane without one stays in MANUAL.
            Action::Mode if c.params.flight_controller && (!c.ap.enabled || c.domain.direct) => {
                let next = c.domain.mode.next();
                put(&mut c, replay::Input::Mode(next));
            }
            Action::Rewind => {
                input.notice = if own_time {
                    "Rewind works without ArduPilot or Betaflight (not yet with them)".into()
                } else {
                    "Back 10 s".into()
                };
            }
            Action::ControlSource if c.ap.enabled => {
                c.domain.direct = !c.domain.direct;
                input.notice = if c.domain.direct {
                    format!("DIRECT: sticks fly the plane ({}); ArduPilot only watches", c.domain.mode.label())
                } else {
                    "ARDUPILOT flies the plane".into()
                };
            }
            Action::Rates => {
                let high = !c.domain.high_rates;
                put(&mut c, replay::Input::Rates(high));
            }
            Action::Pause => c.domain.paused = !c.domain.paused,
            Action::DiffThrust => {
                let on = !c.domain.diff_thrust;
                put(&mut c, replay::Input::DiffThrust(on));
            }
            Action::Recharge => {
                put(&mut c, replay::Input::Recharge);
                input.notice =
                    format!("Fresh {:.0}S {:.0} mAh pack", c.params.battery_cells, c.params.battery_capacity_mah);
            }
            Action::ApArm => c.ap.arm_switch = !c.ap.arm_switch,
            Action::ApMode | Action::Mode => {
                c.ap.mode_index = (c.ap.mode_index + 1) % c.params.rc_modes.len().max(1);
            }
            _ => {}
        }
    }

    // Wind controls.
    let mut wind = c.domain.wind;
    if keys.just_pressed(KeyCode::BracketRight) {
        wind.speed = (wind.speed + 1.0).min(15.0);
    }
    if keys.just_pressed(KeyCode::BracketLeft) {
        wind.speed = (wind.speed - 1.0).max(0.0);
    }
    if keys.just_pressed(KeyCode::Period) {
        wind.from_dir += 15f32.to_radians();
    }
    if keys.just_pressed(KeyCode::Comma) {
        wind.from_dir -= 15f32.to_radians();
    }
    if keys.just_pressed(KeyCode::Slash) {
        wind.turbulence = if wind.turbulence >= 0.99 { 0.0 } else { (wind.turbulence + 0.25).min(1.0) };
    }
    if wind != c.domain.wind {
        put(&mut c, replay::Input::Wind(wind));
    }
    drop(put);
    if input.actions.contains(&Action::Rewind)
        && let Some(r) = rec.as_deref_mut()
    {
        r.rewind(&mut c, 10.0);
        *acc = 0.0;
    }

    if own_time {
        // Physics is stepped by the ArduPilot bridge's thread, or Betaflight's.
        return;
    }
    if c.domain.paused {
        *acc = 0.0;
        return;
    }
    *acc += time.delta_secs().min(0.1) * scale.map_or(1.0, |s| s.0);
    while *acc >= PHYSICS_DT {
        match rec.as_deref_mut() {
            Some(r) => r.step(&mut c),
            None => c.step_standalone(PHYSICS_DT),
        }
        *acc -= PHYSICS_DT;
    }
}

const TIPS: &[&str] = &[
    "Hold the throttle above 55% to hand-launch, just like at the field.",
    "Line-of-sight view with auto-zoom (Z) is the closest thing to flying at the field.",
    "Watch the windsock by the pilot box: land into the wind.",
    "ANGLE mode self-levels; switch to MANUAL (M) when you're ready.",
    "Stalls drop a wing: keep your airspeed up in turns near the ground.",
    "Resolution adapts to hold 60 fps. F5 / F6 set it by hand, F7 goes back to automatic.",
    "HOME on the Pro Controller shows the controller layout.",
    "Fly with ArduPilot: run with --ardupilot and start ardupilot/run_sitl.sh.",
];

/// Extra SDL mappings for controllers whose exact USB version isn't in gilrs' bundled
/// database (e.g. Switch Pro Controllers reporting version 0x0200 on macOS).
fn install_controller_mappings() {
    const PRO: &str = "Nintendo Switch Pro Controller,a:b0,b:b1,back:b8,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,dpup:h0.1,guide:b12,leftshoulder:b4,leftstick:b10,lefttrigger:b6,leftx:a0,lefty:a1,rightshoulder:b5,rightstick:b11,righttrigger:b7,rightx:a2,righty:a3,start:b9,x:b2,y:b3,platform:Mac OS X,";
    let mut mappings: Vec<String> = ["030000007e0500000920000000020000", "030000007e0500000920000001020000"]
        .iter()
        .map(|guid| format!("{guid},{PRO}"))
        .collect();
    if let Ok(existing) = std::env::var("SDL_GAMECONTROLLERCONFIG") {
        mappings.insert(0, existing);
    }
    // SAFETY: called first thing in main, before any other threads exist.
    unsafe { std::env::set_var("SDL_GAMECONTROLLERCONFIG", mappings.join("\n")) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use input::{AuxChannels, Sticks};

    /// The sim with the whoop on the ground, and what the pilot does with a radio or the keys.
    struct Whoop(App);

    impl Whoop {
        fn new() -> Self {
            Self::with("air65")
        }

        fn with(aircraft: &str) -> Self {
            let params = (simulation_aircraft::find(aircraft).unwrap().params)();
            let mut input = PilotInput::load();
            (input.wizard, input.calibrate_on_start) = (None, false);
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .init_resource::<ButtonInput<KeyCode>>()
                .insert_resource(SharedSim(Arc::new(Mutex::new(SimCore::new(params, vec![], false, 9002)))))
                .insert_resource(input)
                .add_systems(Update, sim_update);
            Self(app)
        }

        /// One frame; then armed or not, and the mode.
        fn frame(&mut self, aux: Option<(u16, u16)>, throttle: f32, key: Option<Action>) -> (bool, &'static str) {
            let mut input = self.0.world_mut().resource_mut::<PilotInput>();
            input.sticks = Sticks { throttle, ..Default::default() };
            input.radio_aux = aux.map(|(ch5, ch6)| AuxChannels { ch5, ch6, ch7: 1000, ch8: 1000 });
            input.actions = key.into_iter().collect();
            self.0.update();
            let c = self.0.world().resource::<SharedSim>().0.lock().unwrap();
            (c.domain.armed, c.domain.mode.label())
        }
    }

    /// The radio's switches arm the whoop and pick its mode; the keys B and M do nothing then, and
    /// after a reset the switch has to go off and on.
    #[test]
    fn a_radio_arms_the_whoop_and_picks_its_mode() {
        let mut w = Whoop::new();
        assert_eq!(w.frame(Some((1000, 1000)), 0.0, None), (false, "ANGLE"));
        assert_eq!(w.frame(Some((1000, 1000)), 0.0, Some(Action::ApArm)), (false, "ANGLE"));
        assert_eq!(w.frame(Some((1000, 1000)), 0.0, Some(Action::Mode)), (false, "ANGLE"));
        assert_eq!(w.frame(Some((2000, 1000)), 0.5, None), (false, "ANGLE"), "the throttle is open");
        assert_eq!(w.frame(Some((1000, 1500)), 0.0, None), (false, "HORIZON"));
        assert_eq!(w.frame(Some((2000, 2000)), 0.0, None), (true, "ACRO"));
        assert_eq!(w.frame(Some((2000, 1000)), 0.0, Some(Action::Reset)), (false, "ANGLE"));
        assert_eq!(w.frame(Some((2000, 1000)), 0.0, None), (false, "ANGLE"));
        w.frame(Some((1000, 1000)), 0.0, None);
        assert!(!w.frame(Some((2000, 1000)), 0.4, None).0);
        w.frame(Some((1000, 1000)), 0.0, None);
        assert!(w.frame(Some((2000, 1000)), 0.0, None).0);
        assert!(!w.frame(None, 0.0, None).0, "unplugged, it disarms");
    }

    /// The radio on its serial line (`--flight-computer`) flies the whoop as the real one's receiver
    /// does: AETR, with CH2 high for nose down, and the switches. A line gone quiet disarms it.
    #[test]
    fn a_radio_on_the_serial_line_flies_the_whoop() {
        let mut w = Whoop::new();
        let mut line = |ch: [u16; 6]| {
            let mut rc = [1000u16; 16];
            rc[..6].copy_from_slice(&ch);
            w.0.world().resource::<SharedSim>().0.lock().unwrap().uart_rc = Some(rc);
            let (armed, mode) = w.frame(None, 0.7, None);
            (armed, mode, w.0.world().resource::<SharedSim>().0.lock().unwrap().domain.sticks)
        };
        assert_eq!(line([1500, 1500, 1000, 1500, 1000, 1000]), (false, "ANGLE", Sticks::default()));
        assert_eq!(line([1500, 1500, 1000, 1500, 2000, 1500]), (true, "HORIZON", Sticks::default()));
        let flown = Sticks { roll: 1.0, pitch: -0.5, throttle: 0.6, yaw: -1.0 };
        assert_eq!(line([2000, 1750, 1600, 1000, 2000, 2000]), (true, "ACRO", flown));
        let quiet = aviation_computer::FlightComputer::new().channels(0.0);
        w.0.world().resource::<SharedSim>().0.lock().unwrap().uart_rc = Some(quiet);
        assert_eq!(w.frame(None, 0.7, None), (false, "ACRO"), "no link: disarmed, in the mode it had");
    }

    /// Without a radio B arms and disarms, one press each, and M goes round the modes.
    #[test]
    fn the_keyboard_arms_the_whoop_and_picks_its_mode() {
        let mut w = Whoop::new();
        assert!(!w.frame(None, 0.5, Some(Action::ApArm)).0, "the throttle is open");
        assert!(w.frame(None, 0.0, Some(Action::ApArm)).0, "one press");
        assert!(w.frame(None, 0.0, None).0);
        assert!(!w.frame(None, 0.0, Some(Action::Reset)).0);
        assert!(w.frame(None, 0.0, Some(Action::ApArm)).0, "one press after a reset");
        assert!(!w.frame(None, 0.0, Some(Action::ApArm)).0);
        let modes: Vec<_> = (0..3).map(|_| w.frame(None, 0.0, Some(Action::Mode)).1).collect();
        assert_eq!(modes, ["HORIZON", "ACRO", "ANGLE"]);
    }

    /// On its back, F and B put the whoop in turtle mode, and F again ends it, disarmed. In the air F
    /// does not disarm it.
    #[test]
    fn the_keyboard_switches_turtle_mode() {
        let mut w = Whoop::new();
        let core = w.0.world().resource::<SharedSim>().0.clone();
        let state = |c: &sim::SimCore| (c.domain.turtle, c.domain.armed, c.domain.flipping);
        core.lock().unwrap().domain.state.on_ground = true;
        w.frame(None, 0.0, Some(Action::ApArm));
        core.lock().unwrap().domain.state.on_ground = true;
        w.frame(None, 0.0, Some(Action::Turtle));
        assert_eq!(state(&core.lock().unwrap()), (true, false, false), "it disarms on the ground");
        w.frame(None, 0.0, Some(Action::ApArm));
        assert_eq!(state(&core.lock().unwrap()), (true, true, true));
        w.frame(None, 0.0, Some(Action::Turtle));
        assert_eq!(state(&core.lock().unwrap()), (false, false, false));
        w.frame(None, 0.0, Some(Action::ApArm));
        {
            let mut c = core.lock().unwrap();
            c.domain.state.on_ground = false;
            c.domain.state.pos.y += 20.0;
        }
        w.frame(None, 0.0, Some(Action::Turtle));
        assert_eq!(state(&core.lock().unwrap()), (true, true, false), "in the air it flies on");
        w.frame(None, 0.0, Some(Action::Reset));
        assert_eq!(state(&core.lock().unwrap()), (false, false, false));
    }

    /// Every plane is flown by a radio on its serial line. CH2 is ArduPlane's: high is nose up.
    #[test]
    fn a_radio_on_its_serial_line_flies_the_ranger() {
        let mut w = Whoop::with("t1s-ranger");
        let mut rc = [1500; 16];
        (rc[0], rc[1], rc[2], rc[3]) = (2000, 1250, 1600, 1000);
        w.0.world().resource::<SharedSim>().0.lock().unwrap().uart_rc = Some(rc);
        w.frame(None, 0.0, None);
        let s = w.0.world().resource::<SharedSim>().0.lock().unwrap().domain.sticks;
        assert_eq!((s.roll, s.pitch, s.yaw), (1.0, -0.5, -1.0));
        assert!((s.throttle - 0.6).abs() < 1e-3);
        // Lost: the keys have it.
        rc[2] = aviation_computer::FAILSAFE_THROTTLE;
        w.0.world().resource::<SharedSim>().0.lock().unwrap().uart_rc = Some(rc);
        w.frame(None, 0.2, None);
        assert_eq!(w.0.world().resource::<SharedSim>().0.lock().unwrap().domain.sticks.throttle, 0.2);
    }

    /// Crashed with the arm switch on and the throttle open, the whoop comes back by itself after
    /// 20 s, disarmed. The HUD's steps then lead through the switches, and go when it flies.
    #[test]
    fn a_crashed_whoop_comes_back_and_the_steps_lead_to_the_next_flight() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;
        let mut w = Whoop::new();
        w.0.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(50)));
        let core = w.0.world().resource::<SharedSim>().0.clone();
        let mut watch = takeoff::Watch::default();
        let mut fly = |w: &mut Whoop, secs: f32, on: bool, throttle: f32| {
            for _ in 0..(secs * 20.0) as u32 {
                w.frame(Some((if on { 2000 } else { 1000 }, 1000)), throttle, None);
                watch.update(&core.lock().unwrap());
            }
            let c = core.lock().unwrap();
            let next = takeoff::steps(&c, &watch, takeoff::Hands::Radio).into_iter().find(|s| !s.done).unwrap();
            (c.domain.state.phase == simulation_physics::Phase::Crashed, watch.flown, next.text)
        };
        fly(&mut w, 1.0, false, 0.0);
        fly(&mut w, 0.5, true, 0.0);
        assert!(fly(&mut w, 1.0, true, 0.6).1, "it flies");
        core.lock().unwrap().domain.state.phase = simulation_physics::Phase::Crashed;
        assert!(fly(&mut w, 19.0, true, 0.6).0, "still down");
        assert_eq!(fly(&mut w, 3.0, true, 0.6), (false, false, "Throttle stick all the way down".into()));
        assert_eq!(fly(&mut w, 0.5, true, 0.0).2, "Flip SA (arm, CH5) OFF");
        assert_eq!(fly(&mut w, 0.5, false, 0.0).2, "Flip SA (arm, CH5) ON");
        assert!(fly(&mut w, 0.5, true, 0.0).2.starts_with("Lift off"));
        assert!(fly(&mut w, 1.0, true, 0.6).1, "it flies again");
    }
}

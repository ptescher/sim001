//! `--expect [suite] [--docs dir]`: runs the acceptance tests in `expectations/` against the
//! live sim and, with `--docs`, writes the documentation with real screenshots.
//!
//! The runner works on a thread of its own, through a driver that turns every call into a
//! request for the `serve` system. Events are real key presses, injected just before the input
//! system reads the keyboard, so they take the same path as a pilot's. The throttle and pitch
//! stick are held the way a radio holds them, written over the pilot's input every frame.
//! Waiting (settling after an action, polling a check) counts real time, frame by frame.

use crate::camera::{CamMode, CamState};
use crate::hud::HudState;
use crate::input::PilotInput;
use crate::loading::{AppState, Shown};
use crate::places::Start;
use crate::sim::{FlightMode, SimCore, Sticks};
use crate::stunts::Stunt;
use crate::{SharedSim, SimSet};
use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::WindowOccluded;
use expectation_harness::{Acceptance, Driver, Need, Progress, RunOptions};
use expectation_model::{Event, Value, Variable};
use recreation_games::{Clock, Errand, Kind, StandIn};
use recreation_tricks::{Mode, Trick};
use simulation_physics::{Phase, Shape, tree};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use visualization_engine::clubhouse;
use visualization_sound::Sound;

/// What each event of the vocabulary presses.
const KEYS: &[(&str, KeyCode)] = &[
    ("pilot throws the plane", KeyCode::Space),
    ("pilot resets the plane", KeyCode::KeyR),
    ("pilot rewinds", KeyCode::Backspace),
    ("pilot changes flight mode", KeyCode::KeyM),
    ("pilot arms the whoop", KeyCode::KeyB),
    ("pilot disarms the whoop", KeyCode::KeyB),
    ("pilot switches turtle mode on", KeyCode::KeyF),
    ("pilot switches turtle mode off", KeyCode::KeyF),
    ("pilot changes rates", KeyCode::KeyL),
    ("pilot toggles differential thrust", KeyCode::KeyX),
    ("pilot changes the view", KeyCode::KeyC),
    ("pilot toggles auto-zoom", KeyCode::KeyZ),
    ("pilot toggles the sound", KeyCode::KeyO),
    ("pilot toggles the help", KeyCode::KeyH),
    ("pilot closes the help", KeyCode::Escape),
    ("pilot toggles pause", KeyCode::KeyP),
    ("pilot fits a fresh battery", KeyCode::KeyV),
    ("pilot starts a race", KeyCode::KeyG),
    ("pilot starts a game of tag", KeyCode::KeyT),
    ("pilot starts the trick lessons", KeyCode::KeyK),
    ("pilot changes the tricks", KeyCode::KeyK),
    ("pilot toggles the game places", KeyCode::KeyI),
    // With ArduPilot flying the plane (a VTOL): B is its arm switch, and 4 sets the throttle to 80 %.
    ("pilot arms the plane", KeyCode::KeyB),
    ("pilot opens the throttle to climb", KeyCode::Digit4),
];

/// Events and states that are ArduPilot's: they are for a run with ArduPilot flying the plane.
const ARDUPILOT: &[&str] =
    &["pilot arms the plane", "pilot opens the throttle to climb", "pilot sends the plane home", "autopilot"];
/// What the sim's own flight modes do: a run with ArduPilot flying the plane has none of it.
const SIM_MODES: &[&str] = &["pilot changes flight mode", "pilot changes rates", "pilot toggles differential thrust"];

/// Events that aren't one key: the stand-in pilot flies them, or the test waits for them.
const FLOWN: &[&str] = &[
    "pilot ends the game",
    "countdown ends",
    "pilot flies a lap",
    "pilot cuts a pylon",
    "pilot tags an opponent",
    "chaser tags the plane",
    "pilot leaves the arena",
    "clock runs out",
    "pilot flies into the place for tag",
    "pilot flies into the place for the lessons",
    "pilot flies a roll",
    "pilot sends the plane home",
    "whoop drifts into a tree",
    "whoop flies fast into a tree",
    "whoop flies into a wall of the clubhouse",
    "whoop climbs into a ceiling of the clubhouse",
    "whoop flies out through the terrace door",
    "pilot turns the whoop over",
    "minute passes",
    "reset countdown ends",
    "scenery is ready",
];

/// States the driver can read (all of them), and the ones it can put in place directly.
const OBSERVED: &[&str] = &[
    "plane",
    "throttle",
    "pitch stick",
    "roll stick",
    "wings",
    "flight mode",
    "whoop",
    "position of the whoop",
    "place of the whoop",
    "turtle mode",
    "rates",
    "differential thrust",
    "view",
    "auto-zoom",
    "sound",
    "help screen",
    "takeoff steps",
    "sim",
    "battery",
    "flight controller",
    "autopilot",
    "game",
    "game clock",
    "opponents",
    "lap count",
    "cut count",
    "chaser",
    "tricks",
    "tricks flown",
    "game places",
    "plane on the loading screen",
    "place on the loading screen",
    "picture on the loading screen",
];
const STICKS: &[&str] = &["throttle", "pitch stick", "roll stick"];
/// Wings within this many degrees of level count as level.
const LEVEL: f32 = 10.0;

/// Time to let the sim settle after an action, and between looks while waiting for a check.
const SETTLE: f32 = 1.5;
const LOOK: f32 = 0.25;
/// Longest the runner waits for the sim to answer (the first request waits for loading).
const ANSWER: Duration = Duration::from_secs(600);
/// Screenshots are scaled to this width and saved as JPEG, to keep the docs small.
const SHOT_WIDTH: u32 = 1280;
/// How many times (a second apart) to retry a screenshot that came out black.
const BLACK_RETRIES: u32 = 120;

type Job = Box<dyn FnOnce(&mut World) + Send>;

enum Request {
    /// Run against the world this frame.
    Now(Job),
    /// Answer once this much time has passed.
    Wait(f32, Sender<()>),
    /// Answer with a JPEG of the next frame.
    Shot(Sender<Shot>),
}

/// What a screenshot request gets back.
enum Shot {
    Jpeg(Vec<u8>),
    /// The frame came out black: the window wasn't being drawn (covered, or on another Space).
    Black,
    Failed,
}

#[derive(Resource)]
struct Remote {
    rx: Mutex<Receiver<Request>>,
    waiting: Option<(f32, Sender<()>)>,
    /// A screenshot waiting for the window to be visible, and how long it has been.
    shot: Option<(Sender<Shot>, f32)>,
    told_hidden: bool,
}

/// Whether the window is hidden from view. macOS doesn't draw a hidden window, so a
/// screenshot then would be black; screenshots wait until it's visible again.
#[derive(Resource, Default)]
struct Occluded(bool);

/// Keys pressed this frame, released the next.
#[derive(Resource, Default)]
struct Pressed(Vec<KeyCode>);

/// How long one test may take (`SIM001_EXPECT_TIMEOUT`): the longest, a hover tutorial that arms,
/// lifts off, holds and lands with ArduPilot, takes ~70 s.
const TEST_SECS: u64 = 100;

/// How much faster than real time the tests run the sim (`SIM001_EXPECT_SPEED`, default 8). The
/// stand-in pilot flies inside the physics loop, so it flies the same at any speed.
#[derive(Resource, Clone, Copy)]
pub struct TimeScale(pub f32);

/// The stand-in pilot and the sticks the test holds: the sticks as the test holds them, and a
/// stand-in that flies them in a game (by default racing, or loitering in tag, or what it is
/// told to do).
#[derive(Default)]
struct Standin {
    held: Sticks,
    errand: Option<Errand>,
    pilot: StandIn,
    /// A trick it flies, outside a game.
    stunt: Option<Stunt>,
}

type Shared = Arc<Mutex<Standin>>;

/// Load and check the suite before anything opens, then start the runner thread.
pub fn plugin(
    app: &mut App,
    suite: PathBuf,
    docs: Option<PathBuf>,
    params: &simulation_aircraft::AircraftParams,
    ardupilot_flying: bool,
    aircraft: &'static str,
    services: expectation_harness::service::Services,
) {
    let (flight_controller, fitted) = (params.flight_controller, fitted(params));
    // ArduPilot steps the physics in real time, so what the tests wait for can't run any faster.
    let speed: f32 = if ardupilot_flying { 1.0 } else { 8.0 };
    let scale = TimeScale(
        std::env::var("SIM001_EXPECT_SPEED").ok().and_then(|v| v.parse().ok()).unwrap_or(speed).clamp(1.0, 20.0),
    );
    let acceptance = match Acceptance::load(&suite) {
        Ok(a) => a.with_coverage(),
        Err(e) => {
            eprint!("{e}");
            std::process::exit(1);
        }
    };
    // SIM001_EXPECT_ONLY=<text>: run only the tests whose title has it (while working on them).
    let mut acceptance = acceptance;
    if let Ok(only) = std::env::var("SIM001_EXPECT_ONLY") {
        acceptance.plans.retain(|p| p.title.contains(&only));
    }
    println!("expect: {} tests from {}", acceptance.plans.len(), suite.display());

    let (tx, rx) = channel();
    app.insert_resource(Remote { rx: Mutex::new(rx), waiting: None, shot: None, told_hidden: false })
        .init_resource::<Pressed>()
        .insert_resource(scale)
        .init_resource::<Occluded>()
        .add_systems(Update, track_occlusion)
        .add_systems(Update, serve.before(SimSet::Input).run_if(in_state(AppState::Running)));
    let standin: Shared = Arc::default();
    let core = app.world().resource::<SharedSim>().0.clone();
    install_standin(&core, standin.clone());

    std::thread::spawn(move || {
        let mut services = services;
        let suite_time = suite_budget::Budget::from_env();
        let mut driver = SimDriver {
            tx,
            flight_controller,
            fitted,
            ardupilot_flying,
            standin,
            suite_time: Some(suite_time),
            core: Some(core),
            deadline: Mutex::new(None),
            needs: if services.is_empty() { vec![] } else { vec!["ardupilot".to_string()] },
        };
        let opts = RunOptions { docs_dir: docs.clone(), patience: 100, share_starts: false, ..Default::default() };
        let mut report = expectation_story::Report::default();
        let began = std::time::Instant::now();
        for plan in &acceptance.plans {
            let started = std::time::Instant::now();
            if suite_time.spent() {
                let r = suite_time.ran_out(&acceptance.suite, plan, &driver);
                if matches!(r.status, expectation_story::Status::Failed) {
                    println!(
                        "expect: ✗ {} (no time left in the suite's {} s)",
                        plan.title,
                        suite_time.limit().as_secs()
                    );
                }
                report.results.push(r);
                continue;
            }
            let mut r = expectation_harness::run::run_with(
                &acceptance.suite,
                std::slice::from_ref(plan),
                &mut driver,
                &opts,
                &mut services,
            )
            .results
            .into_iter()
            .next()
            .unwrap();
            // The games are played by computer pilots, and how a game goes is not the same twice:
            // a test that fails once gets one more go, and says so.
            let mut retried = false;
            say_what_ardupilot_did(&driver, &r);
            if matches!(r.status, expectation_story::Status::Failed)
                && !suite_time.spent()
                && std::env::var("SIM001_EXPECT_NO_RETRY").is_err()
            {
                println!("expect: ✗ {} ({:.0} s): trying once more", plan.title, started.elapsed().as_secs_f32());
                r = expectation_harness::run::run_with(
                    &acceptance.suite,
                    std::slice::from_ref(plan),
                    &mut driver,
                    &opts,
                    &mut services,
                )
                .results
                .into_iter()
                .next()
                .unwrap();
                retried = true;
                say_what_ardupilot_did(&driver, &r);
            }
            let took = started.elapsed().as_secs_f32();
            let again = if retried { ", on the second go" } else { "" };
            match r.status {
                expectation_story::Status::Passed => println!("expect: ✓ {} ({took:.0} s{again})", plan.title),
                // Another system's test: counted at the end rather than listed.
                expectation_story::Status::Unsupported => {}
                _ => println!("expect: ✗ {} ({took:.0} s)", plan.title),
            }
            report.results.push(r);
        }
        if let Some(dir) = &docs {
            // Saved as the sim's results, and merged with any other runner's (the ground
            // station's, one day) before the docs are written.
            match acceptance.publish(
                dir,
                // Each plane ArduPilot flies has results of its own.
                &if ardupilot_flying {
                    if aircraft == "t1s-vtol" { "sim-vtol".to_string() } else { format!("sim-{aircraft}") }
                } else if flight_controller {
                    "sim-flight-controller".to_string()
                } else if fitted == "Betaflight" {
                    format!("sim-{aircraft}")
                } else {
                    "sim".to_string()
                },
                &report,
            ) {
                Ok(_) => println!("expect: wrote the docs to {}", dir.display()),
                Err(e) => eprintln!("expect: couldn't write the docs to {}: {e}", dir.display()),
            }
        }
        println!("expect: {} tests in {:.0} s", report.results.len(), began.elapsed().as_secs_f32());
        let unsupported = report.count(expectation_story::Status::Unsupported);
        if unsupported > 0 {
            println!("expect: {unsupported} tests need a driver the sim doesn't have yet (the ground station's)");
        }
        if !report.passed() {
            eprint!("{}", report.failures(&acceptance.suite, &acceptance.plans));
        }
        let exit = if report.passed() { AppExit::Success } else { AppExit::from_code(1) };
        // The last test's time may have run out: quitting is not part of it.
        *driver.deadline.lock().unwrap() = None;
        let _ = driver.call(move |w| w.write_message(exit));
    });
}

/// Answers the runner's requests, between frames' input handling.
fn serve(world: &mut World) {
    for key in std::mem::take(&mut world.resource_mut::<Pressed>().0) {
        world.resource_mut::<ButtonInput<KeyCode>>().release(key);
    }
    let dt = world.resource::<Time<Real>>().delta_secs();
    // Waits count sim time, which runs faster than the clock.
    let sim_dt = dt * world.resource::<TimeScale>().0;
    let hidden = world.resource::<Occluded>().0;
    world.resource_scope(|world, mut remote: Mut<Remote>| {
        if let Some((tx, visible)) = remote.shot.take() {
            // The UI is drawn offscreen for the tests: the window can be anywhere.
            if let Some(ui) = world.get_resource::<visualization_engine::camera::UiImage>().map(|i| i.0.clone()) {
                if visible < 0.5 {
                    remote.shot = Some((tx, visible + dt));
                } else {
                    let mut tx = Some(tx);
                    world.spawn(Screenshot::image(ui)).observe(move |shot: On<ScreenshotCaptured>| {
                        if let Some(tx) = tx.take() {
                            let _ = tx.send(jpeg(&shot.image));
                        }
                    });
                }
                return;
            }
            if hidden {
                if !remote.told_hidden {
                    println!("expect: the sim window is hidden; screenshots wait until it's on screen");
                    remote.told_hidden = true;
                }
                remote.shot = Some((tx, 0.0));
            } else if visible < 0.5 {
                // Give a window that just came back a moment to draw.
                remote.shot = Some((tx, visible + dt));
            } else {
                remote.told_hidden = false;
                let mut tx = Some(tx);
                world.spawn(Screenshot::primary_window()).observe(move |shot: On<ScreenshotCaptured>| {
                    if let Some(tx) = tx.take() {
                        let _ = tx.send(jpeg(&shot.image));
                    }
                });
            }
            return;
        }
        if let Some((left, tx)) = remote.waiting.take() {
            if left > sim_dt {
                remote.waiting = Some((left - sim_dt, tx));
                return;
            }
            let _ = tx.send(());
        }
        loop {
            let next = remote.rx.lock().unwrap().try_recv();
            match next {
                Ok(Request::Now(job)) => job(world),
                Ok(Request::Wait(secs, tx)) => {
                    remote.waiting = Some((secs, tx));
                    return;
                }
                Ok(Request::Shot(tx)) => {
                    remote.shot = Some((tx, 0.5));
                    return;
                }
                Err(_) => return,
            }
        }
    });
}

fn track_occlusion(mut events: MessageReader<WindowOccluded>, mut occluded: ResMut<Occluded>) {
    for e in events.read() {
        occluded.0 = e.occluded;
    }
}

/// Gives the sim a pilot that flies the plane in a game, as `Standin` says, 60 times a second of
/// sim time.
fn install_standin(sim: &Arc<Mutex<SimCore>>, standin: Shared) {
    sim.lock().unwrap().hook = Some(Box::new(move |c: &mut SimCore, dt: f32| {
        let mut st = standin.lock().unwrap();
        c.domain.sticks = st.held;
        if let Some(stunt) = &mut st.stunt {
            c.domain.sticks = stunt.fly(c, dt);
            return;
        }
        let Some(game) = &c.domain.game else {
            st.errand = None;
            return;
        };
        if !matches!(c.domain.state.phase, Phase::Launching | Phase::Flying) {
            return;
        }
        let errand = st.errand.unwrap_or(match game.kind {
            Kind::Race => Errand::Race,
            Kind::Tag => Errand::Loiter,
        });
        let hands = st.pilot.fly(game, &c.domain.state, errand, &crate::terrain::WorldTerrain, dt);
        // MANUAL moves the surfaces by the stick through the rates and an expo: undo both.
        let rate = if c.domain.high_rates { 1.0 } else { 0.65 };
        c.domain.sticks = Sticks {
            roll: unexpo(hands.aileron / rate, 0.3),
            pitch: unexpo(hands.elevator / rate, 0.3),
            yaw: unexpo(hands.rudder / rate, 0.2),
            throttle: hands.throttle.clamp(0.0, 1.0),
        };
    }));
}

/// The stick that gives `y` through the sim's expo `e·x³ + (1 − e)·x`.
fn unexpo(y: f32, e: f32) -> f32 {
    let y = y.clamp(-1.0, 1.0);
    let mut x = y;
    for _ in 0..8 {
        x -= (e * x * x * x + (1.0 - e) * x - y) / (3.0 * e * x * x + 1.0 - e);
    }
    x.clamp(-1.0, 1.0)
}

/// The frame, scaled down, as JPEG. All black means the window wasn't being drawn.
fn jpeg(image: &Image) -> Shot {
    let Ok(dynamic) = image.clone().try_into_dynamic() else { return Shot::Failed };
    let rgb = dynamic.to_rgb8();
    if rgb.pixels().all(|p| p.0.iter().all(|&c| c < 4)) {
        return Shot::Black;
    }
    let (w, h) = rgb.dimensions();
    let width = SHOT_WIDTH.min(w);
    let small = image::imageops::resize(&rgb, width, h * width / w, image::imageops::FilterType::Triangle);
    let mut out = vec![];
    match image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&small) {
        Ok(()) => Shot::Jpeg(out),
        Err(_) => Shot::Failed,
    }
}

struct SimDriver {
    /// The external services it needs (ArduPilot, for a plane with a flight controller).
    needs: Vec<String>,
    tx: Sender<Request>,
    /// The plane has a flight controller (`--aircraft`).
    flight_controller: bool,
    /// What it has, in the suite's words (see [`fitted`]).
    fitted: &'static str,
    /// ArduPilot flies the plane (a VTOL started with no `--direct`), so the sim's own modes aren't there.
    ardupilot_flying: bool,
    standin: Shared,
    /// The time the whole suite has (`SIM001_SUITE_BUDGET`): a test's deadline is never past it.
    suite_time: Option<suite_budget::Budget>,
    /// The sim's state, to read and change without waiting for a frame.
    core: Option<Arc<Mutex<SimCore>>>,
    /// When the test that is running has to be done (`SIM001_EXPECT_TIMEOUT` s after it starts,
    /// default [`TEST_SECS`]): a test that is not done by then is a failure, and the suite moves on.
    deadline: Mutex<Option<std::time::Instant>>,
}

impl SimDriver {
    /// Waits until the autopilot is stepping the physics (a sim started with `--ardupilot`).
    fn wait_for_autopilot(&self) -> Result<(), String> {
        let started = std::time::Instant::now();
        loop {
            let (enabled, up) = self.sim(|c| (c.ap.enabled, c.ap.connected && c.ap.frame_rate > 0))?;
            if !enabled || up {
                return Ok(());
            }
            if started.elapsed() > self.suite_time.map_or(Duration::from_secs(180), |b| b.cap(Duration::from_secs(180)))
            {
                return Err("ArduPilot never connected: start its SITL container (`ardupilot/run_sitl.sh`)".into());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// An error if the test has used up its time.
    fn out_of_time(&self) -> Result<(), String> {
        if self.deadline.lock().unwrap().is_some_and(|d| std::time::Instant::now() > d) {
            if let Some(b) = self.suite_time.filter(|b| b.spent()) {
                return Err(format!("the suite ran out of time ({} s)", b.limit().as_secs()));
            }
            let secs =
                std::env::var("SIM001_EXPECT_TIMEOUT").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(TEST_SECS);
            return Err(format!("the test ran out of time ({secs} s)"));
        }
        Ok(())
    }

    /// Run `f` against the world on the next frame and return what it returns.
    fn call<T: Send + 'static>(&self, f: impl FnOnce(&mut World) -> T + Send + 'static) -> Result<T, String> {
        self.out_of_time()?;
        let (tx, rx) = channel();
        let job: Job = Box::new(move |w| {
            let _ = tx.send(f(w));
        });
        self.tx.send(Request::Now(job)).map_err(|_| "the sim has quit".to_string())?;
        rx.recv_timeout(ANSWER).map_err(|_| "the sim stopped answering".to_string())
    }

    /// Runs `f` on the sim's state. The state is behind a lock, so this does not wait for a frame
    /// (about 90 ms of a window that draws the 3D view): only what needs the world does.
    fn sim<T: Send + 'static>(&self, f: impl FnOnce(&mut SimCore) -> T + Send + 'static) -> Result<T, String> {
        if let Some(core) = &self.core {
            self.out_of_time()?;
            return Ok(f(&mut core.lock().unwrap()));
        }
        self.call(move |w| f(&mut w.resource::<SharedSim>().0.lock().unwrap()))
    }

    fn wait(&self, secs: f32) -> Result<(), String> {
        self.out_of_time()?;
        let (tx, rx) = channel();
        self.tx.send(Request::Wait(secs, tx)).map_err(|_| "the sim has quit".to_string())?;
        rx.recv_timeout(ANSWER).map_err(|_| "the sim stopped answering".to_string())
    }

    /// Wait up to `secs` of sim time for `done`, saying what it waited for if it never came.
    fn until(
        &self,
        secs: f32,
        what: &str,
        done: impl Fn(&SimCore) -> bool + Send + Clone + 'static,
    ) -> Result<(), String> {
        let mut waited = 0.0;
        while waited < secs {
            let d = done.clone();
            if self.sim(move |c| d(c))? {
                return Ok(());
            }
            self.wait(LOOK)?;
            waited += LOOK;
        }
        // With ArduPilot, say what it was doing: it is the usual reason a wait runs out.
        let seen = self.sim(|c| c.ap.enabled.then(|| c.ap.watch.report(c.ap.vehicle())))?;
        Err(match seen {
            Some(seen) => format!("waited {secs:.0} s for {what}. {seen}"),
            None => format!("waited {secs:.0} s for {what}"),
        })
    }

    /// Give the stand-in pilot a job.
    fn errand(&self, errand: Errand) -> Result<(), String> {
        {
            self.standin.lock().unwrap().errand = Some(errand);
            Ok(())
        }
    }

    /// The events the stand-in pilot flies, or the test waits for: each returns when it has
    /// happened.
    fn fly(&self, event: &str) -> Result<(), String> {
        let laps = |c: &SimCore| c.domain.game.as_ref().map_or(0, |g| g.your_laps());
        let cuts = |c: &SimCore| c.domain.game.as_ref().map_or(0, |g| g.your_cuts());
        let chaser = |c: &SimCore| c.domain.game.as_ref().and_then(|g| g.chaser());
        match event {
            "pilot ends the game" => {
                let key = match self.sim(|c| c.domain.game.as_ref().map(|g| g.kind))? {
                    Some(Kind::Race) => KeyCode::KeyG,
                    Some(Kind::Tag) => KeyCode::KeyT,
                    None => return Err("there is no game to end".into()),
                };
                self.press(key)
            }
            // The sim answers the tests from then on (see `serve`).
            "scenery is ready" => self.call(|_| ()),
            "countdown ends" => self.until(10.0, "GO", |c| {
                c.domain.game.as_ref().is_some_and(|g| !matches!(g.clock, Clock::CountingDown { .. }))
            }),
            "pilot flies a lap" => {
                let before = self.sim(move |c| laps(c))?;
                self.errand(Errand::Race)?;
                self.until(90.0, "a lap", move |c| laps(c) > before)
            }
            "pilot cuts a pylon" => {
                let before = self.sim(move |c| cuts(c))?;
                self.errand(Errand::Cut)?;
                let r = self.until(90.0, "a cut", move |c| cuts(c) > before);
                self.errand(Errand::Race)?;
                r
            }
            "pilot tags an opponent" => {
                self.errand(Errand::Tag)?;
                let r = self.until(120.0, "a tag", move |c| chaser(c).is_some_and(|i| i != 0));
                self.errand(Errand::Loiter)?;
                r
            }
            "chaser tags the plane" => {
                // Fly at the chaser: which plane a chaser goes for is its choice, and the game is
                // only two minutes long.
                self.errand(Errand::Meet)?;
                self.sim(|c| {
                    if let Some(g) = &mut c.domain.game {
                        g.chase_you = true;
                    }
                })?;
                self.until(60.0, "the chaser to tag the plane", move |c| chaser(c) == Some(0))
            }
            "pilot leaves the arena" => {
                self.errand(Errand::LeaveArena)?;
                let r = self.until(60.0, "the plane to leave the arena", move |c| chaser(c) == Some(0));
                self.errand(Errand::Loiter)?;
                r
            }
            "clock runs out" => self.until(150.0, "the end of the game", |c| {
                c.domain.game.as_ref().is_some_and(|g| matches!(g.clock, Clock::Stopped { .. }))
            }),
            "reset countdown ends" => {
                self.until(40.0, "the sim to reset the plane", |c| c.domain.state.phase != Phase::Crashed)
            }
            "pilot flies into the place for tag" => self.fly_into(Start::Tag),
            "pilot flies into the place for the lessons" => self.fly_into(Start::Tricks(Mode::Lessons)),
            "pilot flies a roll" => {
                let flown = |c: &SimCore| c.domain.tricks.as_ref().map_or(0, |t| t.flown.len());
                let before = self.sim(move |c| {
                    // High enough for the trick: the climb is not what the test is about.
                    c.domain.state.pos.y = c.domain.state.pos.y.max(crate::terrain::pilot_pos().y + 60.0);
                    flown(c)
                })?;
                self.standin.lock().unwrap().stunt = Some(Stunt::new(Trick::Roll));
                self.until(20.0, "a roll", move |c| flown(c) > before)
            }
            "minute passes" => self.wait(60.0),
            "pilot turns the whoop over" => self.turn_over(),
            "whoop drifts into a tree" => self.hit_a_tree(3.0),
            "whoop flies fast into a tree" => self.hit_a_tree(10.0),
            // The great room's east wall, the kitchen's ceiling, and out by the terrace door.
            "whoop flies into a wall of the clubhouse" => {
                self.fly_indoors(Vec3::new(0.4, 1.4, 2.2), Vec3::X * 3.0)?;
                self.until(5.0, "the plane to meet the wall", |c| {
                    c.domain.state.phase == Phase::Crashed || c.domain.state.vel.x < 0.0
                })
            }
            "whoop climbs into a ceiling of the clubhouse" => {
                let floor = self.fly_indoors(Vec3::new(3.0, 2.2, -1.2), Vec3::Y * 3.0)?;
                self.until(5.0, "the plane to meet the ceiling", |c| {
                    c.domain.state.phase == Phase::Crashed || c.domain.state.vel.y < 0.0
                })?;
                let high = self.sim(move |c| c.domain.state.pos.y - floor)?;
                if high > 2.5 { Ok(()) } else { Err(format!("it turned back {high:.2} m up, under the ceiling")) }
            }
            "whoop flies out through the terrace door" => {
                self.fly_indoors(Vec3::new(-4.0, 1.3, -4.8), Vec3::NEG_Z * 4.0)?;
                self.until(5.0, "the plane to be outdoors", |c| {
                    c.domain.state.phase == Phase::Crashed || !clubhouse::indoors(c.domain.state.pos)
                })
            }
            other => Err(format!("no way to do `{other}`")),
        }
    }

    /// Puts the plane in level flight a little before a place, and waits until it has flown in. The
    /// stand-in keeps it flying from there.
    fn fly_into(&self, start: Start) -> Result<(), String> {
        self.sim(move |c| {
            let p = c.places.iter().find(|p| p.start == start).copied().expect("every place is there");
            c.domain.state.phase = Phase::Flying;
            c.domain.state.on_ground = false;
            (c.domain.state.pos, c.domain.state.vel) = (p.at + Vec3::Z * 2.0 * p.radius, Vec3::NEG_Z * 18.0);
            (c.domain.state.rot, c.domain.state.omega) = (Quat::IDENTITY, Vec3::ZERO);
        })?;
        self.until(5.0, "the plane to fly into the place", |c| c.domain.game.is_some() || c.domain.tricks.is_some())
    }

    /// Holds the stick to the right until the whoop goes over, and waits until it lies still.
    fn turn_over(&self) -> Result<(), String> {
        let up = |c: &SimCore| (c.domain.state.rot * Vec3::Y).y;
        self.standin.lock().unwrap().held.roll = 1.0;
        let over = self.until(5.0, "the whoop to go over", move |c| up(c) > 0.2);
        self.standin.lock().unwrap().held.roll = 0.0;
        over?;
        self.until(5.0, "the whoop to lie still", |c| c.domain.state.on_ground && c.domain.state.vel.length() < 0.1)
    }

    /// Puts the plane 30 cm from the branches of a spruce, half-way up it, flying straight at the
    /// trunk at `speed` (m/s), and waits until it has met them.
    fn hit_a_tree(&self, speed: f32) -> Result<(), String> {
        let into = self
            .sim(move |c| {
                let spruce = c.obstacles.all().iter().find(|o| o.shape == Shape::Conifer)?;
                let into = c.domain.state.rot * Vec3::NEG_Z;
                let into = Vec3::new(into.x, 0.0, into.z).normalize_or(Vec3::NEG_Z);
                // (Right beside them: with the throttle up it climbs, and would pass over a cone.)
                let trunk = spruce.pos.with_y(0.5 * (spruce.pos.y + spruce.top));
                let mut out = (0..200).map(|k| trunk - into * (0.1 * k as f32));
                let beside = out.find(|&p| tree::touches(spruce, p, 0.0).next().is_none())?;
                c.domain.state.pos = beside - into * 0.3;
                (c.domain.state.vel, c.domain.state.omega) = (into * speed, Vec3::ZERO);
                Some(into)
            })?
            .ok_or("there is no spruce here")?;
        self.until(10.0, "the plane to meet the tree", move |c| {
            c.domain.state.phase == Phase::Crashed || c.domain.state.vel.dot(into) < 0.0
        })
    }

    /// Puts the plane at `at` in the clubhouse (from the middle of its floor), flying at `vel` (m/s).
    /// Returns how high the floor is.
    fn fly_indoors(&self, at: Vec3, vel: Vec3) -> Result<f32, String> {
        let floor = clubhouse::clubhouse().ok_or("there is no clubhouse here")?.origin;
        self.sim(move |c| {
            c.domain.state.pos = floor + at;
            (c.domain.state.vel, c.domain.state.omega) = (vel, Vec3::ZERO);
            floor.y
        })
    }

    /// Flips the arm switch once ArduPilot's pre-arm checks pass: it looks at the switch when it
    /// changes, so a press before they pass is lost.
    fn arm(&self) -> Result<(), String> {
        self.until(180.0, "ArduPilot's pre-arm checks to pass", |c| c.ap.prearm_ok)?;
        self.until(60.0, "ArduPilot's estimator to be ready", |c| c.ap.watch.estimator_ready())?;
        self.press(KeyCode::KeyB)
    }

    /// Whether the autopilot says it is armed (its heartbeat, as the HUD reads it).
    fn autopilot_armed(&self) -> Result<bool, String> {
        // The first heartbeat comes a moment after the link.
        self.until(30.0, "ArduPilot's heartbeat", |c| c.ap.vehicle().is_some())?;
        self.sim(|c| c.ap.vehicle().is_some_and(|(armed, _)| armed))
    }

    fn press(&self, key: KeyCode) -> Result<(), String> {
        self.call(move |w| {
            w.resource_mut::<ButtonInput<KeyCode>>().press(key);
            w.resource_mut::<Pressed>().0.push(key);
        })
    }
}

/// A failed test with ArduPilot flying the plane: what ArduPilot was doing when it ended.
fn say_what_ardupilot_did(driver: &SimDriver, r: &expectation_story::PlanResult) {
    if !matches!(r.status, expectation_story::Status::Failed) {
        return;
    }
    if let Ok(Some(seen)) = driver.sim(|c| c.ap.enabled.then(|| c.ap.watch.report(c.ap.vehicle()))) {
        println!("expect:   {seen}");
    }
}

/// What the plane has for a flight controller, in the suite's words.
fn fitted(p: &simulation_aircraft::AircraftParams) -> &'static str {
    match (p.flight_controller, p.betaflight) {
        (true, _) => "fitted",
        (false, Some(_)) => "Betaflight",
        (false, None) => "missing",
    }
}

fn enum_value(v: &Value) -> Result<String, String> {
    v.as_str().map(str::to_string).ok_or_else(|| format!("expected a name, got {v}"))
}

fn on_off(on: bool, yes: &'static str, no: &'static str) -> Value {
    Value::from(if on { yes } else { no })
}

impl Driver for SimDriver {
    fn needs(&self) -> Vec<String> {
        self.needs.clone()
    }

    /// Flown by ArduPilot, a test starts on a fresh one: disarmed, on the ground, its estimators at rest.
    fn fresh(&self) -> Vec<String> {
        if self.ardupilot_flying { self.needs.clone() } else { vec![] }
    }

    /// Back to the Background: in hand, sticks centred, MANUAL, high rates, differential
    /// thrust on, line of sight with auto-zoom, no help, running, a full battery. Controllers
    /// are ignored from here on, so a connected gamepad can't change what the keys do.
    fn reset(&mut self) -> Result<(), String> {
        // Getting ready is not the test's time: its clock starts when this is done.
        *self.deadline.lock().unwrap() = None;
        // With ArduPilot flying the plane, a test starts on a fresh one: disarmed, on the ground.
        if self.ardupilot_flying {
            // (The harness has started ArduPilot afresh, see `fresh`.)
            self.sim(|c| {
                c.ap.connected = false;
                c.ap.gcs = None;
                c.ap.prearm_ok = false;
                c.ap.watch = Default::default();
                c.ap.arm_switch = false;
                c.ap.mode_index = 0;
            })?;
            std::thread::sleep(Duration::from_secs(2));
        }
        // With ArduPilot, the plane only moves when its autopilot is there to step the physics.
        self.wait_for_autopilot()?;
        {
            let mut st = self.standin.lock().unwrap();
            st.errand = None;
            st.stunt = None;
            st.held = Sticks::default();
        }
        let whoop = self.fitted == "Betaflight";
        let done = self.call(move |w| {
            {
                let sim = w.resource::<SharedSim>().0.clone();
                let mut c = sim.lock().unwrap();
                c.set_arm_switch(false);
                c.set_turtle_switch(false);
                c.reset();
                c.domain.state.snap_to_hand();
                c.domain.state.recharge();
                // (The whoop starts in ANGLE.)
                c.domain.mode = if whoop { FlightMode::Angle } else { FlightMode::Manual };
                c.domain.high_rates = true;
                c.domain.diff_thrust = true;
                c.domain.paused = false;
                c.domain.game = None;
                c.domain.tricks = None;
                c.domain.places_on = true;
            }
            let mut cam = w.resource_mut::<CamState>();
            cam.mode = CamMode::LineOfSight;
            cam.auto_zoom = true;
            w.resource_mut::<HudState>().show_help = false;
            w.resource_mut::<Sound>().on = true;
            let mut input = w.resource_mut::<PilotInput>();
            input.wizard = None;
            input.keyboard_only = true;
        });
        let secs = std::env::var("SIM001_EXPECT_TIMEOUT").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(TEST_SECS);
        let allowed = Duration::from_secs(secs);
        let allowed = self.suite_time.map_or(allowed, |b| b.cap(allowed));
        *self.deadline.lock().unwrap() = Some(std::time::Instant::now() + allowed);
        done
    }

    fn arrange(&mut self, var: &Variable, value: &Value) -> Result<(), String> {
        let name = || enum_value(value);
        match var.key.as_str() {
            "throttle" | "pitch stick" | "roll stick" => self.set(var, value),
            // Anything else would mean flying it there: the Background already has it in hand,
            // and level.
            "plane" if name()? == "in hand" => Ok(()),
            // As a pilot crashes it: stick forward, throw, and wait for the ground.
            "plane" if name()? == "crashed" => {
                self.standin.lock().unwrap().held.pitch = -1.0;
                self.press(KeyCode::Space)?;
                let crashed = self.until(10.0, "the plane to crash", |c| c.domain.state.phase == Phase::Crashed);
                self.standin.lock().unwrap().held.pitch = 0.0;
                crashed
            }
            // A plane that starts on the ground (a VTOL) is set down there: wait until it rests.
            "plane" if name()? == "on the ground" => self.until(10.0, "the plane resting on the ground", |c| {
                c.domain.state.phase == Phase::Flying && c.domain.state.on_ground && c.domain.state.vel.length() < 0.5
            }),
            "wings" if name()? == "level" => Ok(()),
            "battery" => {
                let percent = value.as_f64().ok_or("the battery needs a number")? as f32;
                // (A limit such as "at least 99 %" is a full battery.)
                let left = if percent >= 99.0 { 1.0 } else { percent / 100.0 };
                self.sim(move |c| c.domain.state.used_mah = (1.0 - left) * c.params.battery_capacity_mah)
            }
            "flight mode" => {
                let mode = match name()?.as_str() {
                    "MANUAL" => FlightMode::Manual,
                    "ANGLE" => FlightMode::Angle,
                    "HORIZON" => FlightMode::Horizon,
                    _ => FlightMode::Acro,
                };
                self.sim(move |c| c.domain.mode = mode)
            }
            "whoop" => {
                let armed = name()? == "armed";
                self.sim(move |c| {
                    c.set_arm_switch(false);
                    c.set_arm_switch(armed);
                })
            }
            // As a crash leaves it: dropped on its back.
            "position of the whoop" => {
                let over = name()? == "upside down";
                self.sim(move |c| {
                    if over != c.turned_over() {
                        c.domain.state.rot *= bevy::math::Quat::from_rotation_z(std::f32::consts::PI);
                        c.domain.state.pos.y += 0.1;
                    }
                })?;
                self.until(5.0, "the whoop to lie still", move |c| {
                    c.domain.state.on_ground && c.domain.state.vel.length() < 0.1 && c.turned_over() == over
                })
            }
            "turtle mode" => {
                let on = name()? == "on";
                self.sim(move |c| c.set_turtle_switch(on))
            }
            "rates" => {
                let high = name()? == "high";
                self.sim(move |c| c.domain.high_rates = high)
            }
            "differential thrust" => {
                let on = name()? == "on";
                self.sim(move |c| c.domain.diff_thrust = on)
            }
            "autopilot" => {
                let want = name()?;
                if self.autopilot_armed()? == (want == "armed") {
                    return Ok(());
                }
                // Arming takes the autopilot a while after it starts: it wants the position and
                // the attitude to settle.
                self.arm()?;
                self.until(30.0, "ArduPilot to arm", move |c| {
                    c.ap.vehicle().is_some_and(|(a, _)| a == (want == "armed"))
                })
            }
            "plane" if self.ardupilot_flying && name()? == "flying" => {
                if !self.autopilot_armed()? {
                    self.arm()?;
                    self.until(30.0, "ArduPilot to arm", |c| c.ap.vehicle().is_some_and(|(a, _)| a))?;
                }
                self.standin.lock().unwrap().held.throttle = 0.8;
                self.press(KeyCode::Digit4)?;
                self.until(60.0, "the plane to lift off", |c| {
                    !c.domain.state.on_ground
                        && c.domain.state.pos.y
                            - crate::terrain::ground_height(c.domain.state.pos.x, c.domain.state.pos.z)
                            > 3.0
                })
            }
            "flight controller" => {
                let want = name()?;
                let have = self.fitted;
                if want == have { Ok(()) } else { Err(format!("the plane's flight controller is {have}, not {want}")) }
            }
            "sim" => {
                let paused = name()? == "paused";
                self.sim(move |c| c.domain.paused = paused)
            }
            "view" => {
                let mode = match name()?.as_str() {
                    "line of sight" => CamMode::LineOfSight,
                    "chase" => CamMode::Chase,
                    _ => CamMode::Fpv,
                };
                self.call(move |w| w.resource_mut::<CamState>().mode = mode)
            }
            "auto-zoom" => {
                let on = name()? == "on";
                self.call(move |w| w.resource_mut::<CamState>().auto_zoom = on)
            }
            "sound" => {
                let on = name()? == "on";
                self.call(move |w| w.resource_mut::<Sound>().on = on)
            }
            "help screen" => {
                let shown = name()? == "shown";
                self.call(move |w| w.resource_mut::<HudState>().show_help = shown)
            }
            "game" => {
                let want = match name()?.as_str() {
                    "a race" => Some(Kind::Race),
                    "tag" => Some(Kind::Tag),
                    _ => None,
                };
                self.sim(move |c| match want {
                    None => c.domain.game = None,
                    Some(kind) if c.domain.game.as_ref().is_none_or(|g| g.kind != kind) => c.toggle_game(kind),
                    Some(_) => {}
                })
            }
            // These follow from the game; they can only be what they already are.
            "takeoff steps" => Ok(()),
            "tricks" => {
                let want = match name()?.as_str() {
                    "lessons" => Some(Mode::Lessons),
                    "call-outs" => Some(Mode::Calls),
                    "freestyle" => Some(Mode::Freestyle),
                    _ => None,
                };
                self.sim(move |c| {
                    while c.domain.tricks.as_ref().map(|t| t.mode) != want {
                        c.next_tricks();
                    }
                })
            }
            "game places" => {
                let on = name()? == "shown";
                self.sim(move |c| c.domain.places_on = on)
            }
            "tricks flown" | "game clock" | "lap count" | "cut count" | "opponents" | "chaser" => {
                let now = self.observe(var)?;
                if now == *value {
                    Ok(())
                } else {
                    Err(format!("{} is {now}, and only the game can make it {value}", var.subject))
                }
            }
            _ => Err(format!("can't put {} in place: {value}", var.subject)),
        }
    }

    fn set(&mut self, var: &Variable, value: &Value) -> Result<(), String> {
        match var.key.as_str() {
            "throttle" => {
                let t = value.as_f64().ok_or("expected a number")? as f32 / 100.0;
                {
                    self.standin.lock().unwrap().held.throttle = t;
                    Ok(())
                }
            }
            "pitch stick" => {
                // Stick forward is nose down.
                let p = match enum_value(value)?.as_str() {
                    "forward" => -1.0,
                    "back" => 1.0,
                    _ => 0.0,
                };
                {
                    self.standin.lock().unwrap().held.pitch = p;
                    Ok(())
                }
            }
            "roll stick" => {
                // Stick right is positive.
                let r = match enum_value(value)?.as_str() {
                    "left" => -1.0,
                    "right" => 1.0,
                    _ => 0.0,
                };
                {
                    self.standin.lock().unwrap().held.roll = r;
                    Ok(())
                }
            }
            _ => Err(format!("{} isn't a stick", var.subject)),
        }
    }

    fn perform(&mut self, event: &Event) -> Result<(), String> {
        if event.key == "pilot arms the plane" {
            return self.arm();
        }
        if event.key == "pilot sends the plane home" {
            // The radio has a button for QRTL (the last on the VTOL, the fifth on the Seeker 3).
            let home = self
                .sim(|c| c.params.rc_modes.iter().position(|m| *m == "QRTL"))?
                .ok_or("this plane's radio has no QRTL")?;
            // (Press N through the modes and the plane would pass FBWA and CRUISE in the hover:
            // a real pilot presses the button.)
            self.sim(move |c| c.ap.mode_index = home)?;
            return Ok(());
        }
        if FLOWN.contains(&event.key.as_str()) {
            return self.fly(&event.key);
        }
        let key = KEYS.iter().find(|(k, _)| *k == event.key).map(|(_, k)| *k).ok_or("no key for it")?;
        if event.key == "pilot opens the throttle to climb" {
            // The test's stand-in pilot holds the sticks, written over the keyboard every frame:
            // hold the 80 % that the key sets.
            self.standin.lock().unwrap().held.throttle = 0.8;
        }
        self.press(key)
    }

    fn observe(&mut self, var: &Variable) -> Result<Value, String> {
        let key = var.key.clone();
        self.call(move |w| {
            let cam = w.resource::<CamState>();
            let (cam_mode, auto_zoom) = (cam.mode, cam.auto_zoom);
            let help = w.resource::<HudState>().show_help;
            let steps = w.resource::<HudState>().steps_shown;
            let sound = w.resource::<Sound>().on;
            let c = w.resource::<SharedSim>().0.lock().unwrap();
            let s = &c.domain.state;
            Ok(match key.as_str() {
                "plane" => Value::from(match s.phase {
                    Phase::Held if s.carry.is_some() => "being carried back",
                    Phase::Held => "in hand",
                    Phase::Launching => "launching",
                    Phase::Flying if s.on_ground => "on the ground",
                    Phase::Flying => "flying",
                    Phase::Crashed => "crashed",
                }),
                "throttle" => Value::from(c.domain.sticks.throttle as f64 * 100.0),
                "pitch stick" => Value::from(match c.domain.sticks.pitch {
                    p if p < -0.5 => "forward",
                    p if p > 0.5 => "back",
                    _ => "centred",
                }),
                "roll stick" => Value::from(match c.domain.sticks.roll {
                    r if r < -0.5 => "left",
                    r if r > 0.5 => "right",
                    _ => "centred",
                }),
                "wings" => {
                    let roll = simulation_physics::euler(s.rot).0.to_degrees();
                    Value::from(if roll.abs() < LEVEL { "level" } else { "banked" })
                }
                "flight mode" => Value::from(c.domain.mode.label()),
                "whoop" => on_off(c.domain.armed, "armed", "disarmed"),
                "position of the whoop" => on_off(c.turned_over(), "upside down", "upright"),
                "place of the whoop" => on_off(clubhouse::indoors(s.pos), "indoors", "outdoors"),
                "turtle mode" => on_off(c.domain.turtle, "on", "off"),
                "rates" => on_off(c.domain.high_rates, "high", "low"),
                "differential thrust" => on_off(c.domain.diff_thrust, "on", "off"),
                "view" => Value::from(match cam_mode {
                    CamMode::LineOfSight => "line of sight",
                    CamMode::Chase => "chase",
                    CamMode::Fpv => "FPV",
                }),
                "auto-zoom" => on_off(auto_zoom, "on", "off"),
                "sound" => on_off(sound, "on", "off"),
                "help screen" => on_off(help, "shown", "hidden"),
                "takeoff steps" => on_off(steps, "shown", "hidden"),
                "sim" => on_off(c.domain.paused, "paused", "running"),
                "flight controller" => Value::from(fitted(&c.params)),
                // What the loading screen had on it: it is gone by the time a test runs.
                "plane on the loading screen" => {
                    let title = &w.resource::<Shown>().title;
                    // The spec's names leave out the maker.
                    let names = ["T1-S Ranger", "T1-S VTOL", "T2 Cruza", "Seeker 3", "Air65 II"];
                    let name = names.iter().find(|n| title.contains(**n));
                    Value::from(*name.ok_or_else(|| format!("the loading screen says {title:?}"))?)
                }
                "place on the loading screen" => Value::from(match w.resource::<Shown>().place.as_str() {
                    "Alpine Valley" => "Alpine Valley",
                    "Alpine Winter" => "Alpine Winter",
                    "Alpine Clubhouse" => "Alpine Clubhouse",
                    _ => "another place",
                }),
                "picture on the loading screen" => on_off(w.resource::<Shown>().picture, "the place", "missing"),
                "autopilot" => match c.ap.vehicle() {
                    Some((armed, _)) => Value::from(if armed { "armed" } else { "disarmed" }),
                    None => return Err("ArduPilot is not reporting (its heartbeat is missing)".into()),
                },
                "battery" => Value::from((1.0 - s.used_mah / c.params.battery_capacity_mah).max(0.0) as f64 * 100.0),
                "game" => Value::from(match c.domain.game.as_ref().map(|g| g.kind) {
                    None => "free flight",
                    Some(Kind::Race) => "a race",
                    Some(Kind::Tag) => "tag",
                }),
                "game clock" => Value::from(match c.domain.game.as_ref().map(|g| g.clock) {
                    None => "off",
                    Some(Clock::Waiting) => "waiting for takeoff",
                    Some(Clock::CountingDown { .. }) => "counting down",
                    Some(Clock::Running { .. }) => "running",
                    Some(Clock::Stopped { .. }) => "stopped",
                }),
                "opponents" => {
                    let Some(g) = &c.domain.game else { return Err("there are no opponents without a game".into()) };
                    let all =
                        |f: &dyn Fn(&simulation_physics::FlightState) -> bool| g.opponents.iter().all(|o| f(&o.state));
                    Value::from(if all(&|s| s.phase == Phase::Held) {
                        "in hand"
                    } else if g.opponents.iter().any(|o| o.state.phase == Phase::Crashed) {
                        "down"
                    } else if all(&|s| s.phase == Phase::Flying && !s.on_ground) {
                        "flying"
                    } else {
                        "launching"
                    })
                }
                "tricks" => Value::from(match c.domain.tricks.as_ref().map(|t| t.mode) {
                    None => "off",
                    Some(Mode::Lessons) => "lessons",
                    Some(Mode::Calls) => "call-outs",
                    Some(Mode::Freestyle) => "freestyle",
                }),
                "tricks flown" => Value::from(c.domain.tricks.as_ref().map_or(0, |t| t.flown.len()) as f64),
                "game places" => on_off(c.domain.places_on, "shown", "hidden"),
                "lap count" => Value::from(c.domain.game.as_ref().map_or(0, |g| g.your_laps()) as f64),
                "cut count" => Value::from(c.domain.game.as_ref().map_or(0, |g| g.your_cuts()) as f64),
                "chaser" => match c.domain.game.as_ref().and_then(|g| g.chaser()) {
                    Some(0) => Value::from("you"),
                    Some(_) => Value::from("an opponent"),
                    None => return Err("nobody is it outside a game of tag".into()),
                },
                other => return Err(format!("no way to observe `{other}`")),
            })
        })?
    }

    fn settle(&mut self) {
        let _ = self.wait(SETTLE);
    }

    fn advance(&mut self) -> Progress {
        match self.wait(LOOK) {
            Ok(()) => Progress::Advanced,
            Err(_) => Progress::Static,
        }
    }

    /// A black frame means the window is covered or on another Space, where macOS doesn't
    /// draw it: wait for it to come back (saying so once) rather than lose the picture.
    fn screenshot(&mut self) -> Result<Option<expectation_harness::Screenshot>, String> {
        for attempt in 0..BLACK_RETRIES {
            let (tx, rx) = channel();
            self.tx.send(Request::Shot(tx)).map_err(|_| "the sim has quit".to_string())?;
            match rx.recv_timeout(ANSWER).map_err(|_| "no screenshot arrived".to_string())? {
                Shot::Jpeg(bytes) => return Ok(Some(expectation_harness::Screenshot::jpeg(bytes))),
                Shot::Failed => return Ok(None),
                Shot::Black => {
                    if attempt == 0 {
                        println!("expect: the sim window isn't being drawn (covered?); waiting for it to show");
                    }
                    self.wait(1.0)?;
                }
            }
        }
        println!("expect: gave up waiting for the window; leaving this screenshot out");
        Ok(None)
    }

    /// The plane in the sim is the one it was started with: a test that starts with a flight
    /// controller can't be arranged on a plane without one.
    fn can_arrange(&self, var: &Variable, value: &Value) -> bool {
        // Flown from the sticks (`--direct`), a plane with a flight controller starts in the hand,
        // as the plain one does: it is never set down on the ground.
        let in_hand_only = self.flight_controller && !self.ardupilot_flying;
        if var.key == "plane" && value.as_str() == Some("on the ground") && in_hand_only {
            return false;
        }
        var.key != "flight controller" || value.as_str() == Some(self.fitted)
    }

    fn supports(&self, need: Need<'_>) -> bool {
        let key = match need {
            Need::Observe(v) | Need::Arrange(v) | Need::Set(v) => v.key.as_str(),
            Need::Perform(e) => e.key.as_str(),
        };
        // ArduPilot's own steps need ArduPilot flying the plane, and the sim's flight modes need it not to.
        let sim_mode_event = matches!(need, Need::Perform(_)) && SIM_MODES.contains(&key);
        if ARDUPILOT.contains(&key) && !self.ardupilot_flying || sim_mode_event && self.ardupilot_flying {
            return false;
        }
        match need {
            Need::Observe(v) | Need::Arrange(v) => OBSERVED.contains(&v.key.as_str()),
            Need::Set(v) => STICKS.contains(&v.key.as_str()),
            Need::Perform(e) => KEYS.iter().any(|(k, _)| *k == e.key) || FLOWN.contains(&e.key.as_str()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stand-in pilot's sticks give the surfaces it wants, through MANUAL's expo.
    #[test]
    fn a_plane_flown_from_the_sticks_is_never_on_the_ground() {
        let a = section_suite::load("sim", None);
        let (tx, _rx) = channel();
        let driver = |flight_controller, ardupilot_flying| SimDriver {
            tx: tx.clone(),
            flight_controller,
            fitted: if flight_controller { "fitted" } else { "missing" },
            ardupilot_flying,
            standin: Default::default(),
            suite_time: None,
            core: None,
            deadline: Mutex::new(None),
            needs: vec![],
        };
        let v = &a.suite.vocabulary;
        let var = a
            .plans
            .iter()
            .flat_map(|p| p.start.iter())
            .map(|(x, _)| v.var(x))
            .find(|var| var.key == "plane")
            .expect("a test that starts with the plane somewhere");
        let value = &Value::from("on the ground");
        assert!(!driver(true, false).can_arrange(var, value), "--direct: it starts in the hand");
        assert!(driver(true, true).can_arrange(var, value), "ArduPilot flying: it is set down");
        assert!(driver(false, false).can_arrange(var, value), "the plain T1-S");
    }

    #[test]
    fn unexpo_undoes_the_expo() {
        for y in [-1.0f32, -0.6, -0.1, 0.0, 0.25, 0.8, 1.0] {
            let x = unexpo(y, 0.3);
            assert!((0.3 * x * x * x + 0.7 * x - y).abs() < 1e-4, "{y}: {x}");
        }
        assert_eq!(unexpo(3.0, 0.3), 1.0);
    }

    /// The suite checks clean (no conflicts, no story relying on unspecified behaviour), and
    /// the driver can do everything its tests need. Running it needs the window: `--expect`.
    #[test]
    fn the_suite_checks_clean_and_the_driver_covers_it() {
        let a = section_suite::load("sim", None);
        let (tx, _rx) = channel();
        let driver = SimDriver {
            tx,
            flight_controller: false,
            fitted: "missing",
            ardupilot_flying: false,
            standin: Default::default(),
            suite_time: None,
            core: None,
            deadline: Mutex::new(None),
            needs: vec![],
        };
        let v = &a.suite.vocabulary;
        let sim = a.suite.sections.iter().find(|s| s.slug == "sim").expect("a sim section").id;
        let ours = a.suite.subtree(sim);
        let plans: Vec<_> = a.plans.iter().filter(|p| ours.contains(&p.section)).collect();
        assert!(!plans.is_empty());
        for plan in &plans {
            for (x, _) in plan.start.iter() {
                assert!(driver.supports(Need::Arrange(v.var(x))), "{}: can't arrange {}", plan.title, v.var(x).subject);
            }
            for c in plan.steps.iter().flat_map(|s| &s.checks).chain(&plan.start_checks) {
                assert!(
                    driver.supports(Need::Observe(v.var(c.var))),
                    "{}: can't observe {}",
                    plan.title,
                    v.var(c.var).subject
                );
            }
            for e in plan.steps.iter().filter_map(|s| s.action.event) {
                assert!(driver.supports(Need::Perform(v.event(e))), "{}: no key for {}", plan.title, v.event(e).text);
            }
        }
        for plan in &plans {
            for step in &plan.steps {
                for x in step.action.changes.vars() {
                    assert!(driver.supports(Need::Set(v.var(x))), "{}: can't set {}", plan.title, v.var(x).subject);
                }
            }
        }
    }
}

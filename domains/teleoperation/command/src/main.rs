//! The commander app of Towers (see plans/towers.md): a person's seat on the game server.
//!
//!   cargo run --release -- --serve                   a game of your own: you command Blue against the computer
//!   cargo run --release -- --serve --red nobody      a game to practise in: nobody commands Red
//!   cargo run --release -- --connect HOST:5955       take the Blue seat of a game someone else runs
//!   cargo run --release -- --team red --watch        watch Red's map, with no orders
//!   cargo run --release -- --serve --no-cameras      the same, with no 3D view and no pictures from the drones
//!   cargo run --release -- --serve --spectate        watch two computer commanders play, with no fog
//!   cargo run --release -- --fly blue:2              fly the second Blue drone in a game of two computer commanders
//!   cargo run --release -- --fly blue:2 --place alpine-winter   the same, in the Alpine Valley in winter

mod bars;
mod bench;
mod cameras;
mod draw_bench;
mod expect;
mod field;
mod ground;
mod place;
mod seat;
mod server;
mod snapshot;
mod station;
mod ui;

use gpui::{
    App, AppContext, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds, WindowOptions, actions, px,
    size,
};
use recreation_towers::Team;
use recreation_towers::seat::{Join, PORT};
use recreation_towers_ground::advisors::AdvisorChoice;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

actions!(towers_app, [Quit]);

const HELP: &str = "\
towers_app [options]
  --serve            start a game server (towers_server, with six ArduPlane SITL drones) and take your seat
  --team blue|red    the team you command or watch (default blue)
  --watch            watch the team's map, with no orders
  --spectate         watch the whole game, with no fog (with --serve, both teams are computer commanders)
  --fly TEAM:N       fly drone N of TEAM (blue:2 is the second Blue drone, a winged one) from its cockpit, in a
                     game of its own where a computer commands each team; the game stops when the cockpit closes
  --tx15-serial DEV  with --fly: a radio on its USB cable in serial mode (its sticks, and its telemetry)
  --place PLACE      with --serve or --fly: where the game is played: valley (the valley of Towers, the
                     default), alpine or alpine-winter (the Alpine Valley in summer or in winter, where
                     the towers and both bases are somewhere new each game, found by scouting)
  --draw N           with --place alpine...: the game drawn from N, the same each time (default: a new one)
  --red X, --blue X  with --serve: who commands the other team: computer (default) or nobody
  --speedup N        with --serve: how fast the drones' time runs (default 1)
  --no-cameras       no 3D battlefield and no pictures from the drones' cameras (with --serve, no 3D view)
  --cameras PORT     the port of the first drone's camera on the 3D view (default 5601)
  --connect ADDR     the game server (default 127.0.0.1:5955)
  --expect [SUITE]   run the acceptance tests in SUITE (default ../../../expectations) against this app,
                     each on a fresh game of its own server (needs the AGENT build of ArduPlane), and exit
  --platform field   with --expect: read the suite as the field and run it on the bench (a ground radio and a
                     flight controller: SIM001_FIELD_RADIO, SIM001_FIELD_FC); without them, nothing is supported yet
  --advisor NAME     the advisor beside your commander: lookahead (the default), none (the default with --expect, which puts its own proposals in the panel), or a command that
                     serves an advisor, such as towers_advisor --claude (costs money). Its proposals
                     are in the ADVISOR panel; press Y or click one to give that order
  --bench-draw       what a draw of the window costs, on a game that nobody plays and in a window that is not
                     shown (no server, no 3D view), and exit
  --only TEXT        with --expect: run only the tests whose title contains TEXT
  --docs DIR         with --expect: write the results and screenshots of the window to DIR (merged with the others')";

/// `--fly`: starts a game of two computer commanders on a free port, flies drone `fly` from the
/// cockpit, and stops the game when the cockpit closes. Returns the exit code.
fn fly_game(fly: &str, speedup: &str, rules: &recreation_towers::Rules, radio: Option<&String>) -> i32 {
    if let Err(e) = server::build(true) {
        eprintln!("{e}");
        return 2;
    }
    let port = server::free_port(PORT).to_string();
    let args = server::fly_server_args(Some(&port), speedup, &server::place_args(rules));
    // No hidden 3D view: nobody watches the drones' cameras, and the cockpit draws its own valley.
    let server = match server::Server::start(&args, false, rules) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    println!("game server started ({}); its log is logs/towers/server.log", args.join(" "));
    let code = match server::fly(fly, Some(&port), rules, radio) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    };
    drop(server);
    code
}

fn main() {
    suite_budget::begin();
    let args = cli::args(HELP);
    let flag = |f: &str| args.iter().any(|a| a == f);
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let team = if arg("--team").is_some_and(|t| t.eq_ignore_ascii_case("red")) { Team::Red } else { Team::Blue };
    let join = if flag("--spectate") {
        Join::Spectate
    } else if flag("--watch") {
        Join::Watch(team)
    } else {
        Join::Command(team)
    };
    if flag("--bench-draw") {
        if let Err(e) = draw_bench::run(gpui_platform::application()) {
            eprintln!("--bench-draw: {e}");
            std::process::exit(1);
        }
        return;
    }
    let expect = flag("--expect");
    // Where the game is played, and which game there it is.
    let draw = arg("--draw").map(|d| {
        d.parse().unwrap_or_else(|_| {
            eprintln!("--draw {d}: a number");
            std::process::exit(2);
        })
    });
    let rules = server::game_rules(arg("--place").as_deref(), draw).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    // A pilot's game: a computer commands each team, and the cockpit is the only window.
    if let Some(fly) = arg("--fly") {
        std::process::exit(fly_game(
            &fly,
            arg("--speedup").as_deref().unwrap_or("1"),
            &rules,
            arg("--tx15-serial").as_ref(),
        ));
    }
    if expect && arg("--platform").is_some_and(|p| p == "field") {
        let suite = args
            .iter()
            .position(|a| a == "--expect")
            .and_then(|i| args.get(i + 1))
            .filter(|a| !a.starts_with("--"))
            .map(PathBuf::from)
            .unwrap_or_else(|| place::Place::from_env().expectations());
        std::process::exit(bench::run(&suite, arg("--only").as_deref()));
    }
    let serve = flag("--serve") || expect;
    // A server of its own takes a free port for its seats (the usual one may be in use), which
    // the app, the 3D view and any restarted game all use.
    let own_port = if serve && arg("--connect").is_none() { Some(server::free_port(PORT)) } else { None };
    let addr = arg("--connect").unwrap_or_else(|| format!("127.0.0.1:{}", own_port.unwrap_or(PORT)));
    let cameras_on = !flag("--no-cameras");

    // The server's arguments: this app's team is a person's; the other team's is the computer's,
    // or nobody's.
    let other = team.other();
    let other_flag = if other == Team::Red { "--red" } else { "--blue" };
    let mut server_args = vec![
        if team == Team::Red { "--red" } else { "--blue" }.to_string(),
        // A spectator commands nobody: both teams are the computer's.
        if join == Join::Spectate { "computer" } else { "person" }.to_string(),
        other_flag.to_string(),
        arg(other_flag).unwrap_or_else(|| "computer".into()),
        "--speedup".to_string(),
        arg("--speedup").unwrap_or_else(|| if expect { "10".into() } else { "1".into() }),
    ];
    if let Some(port) = own_port {
        server_args.extend(["--seat-port".to_string(), port.to_string()]);
    }
    server_args.extend(server::place_args(&rules));
    if expect {
        // The tests play a practice game: nothing of Red's gets in the way of what they check.
        server_args[3] = "nobody".into();
    }
    let server = serve.then(|| {
        if let Err(e) = server::build(cameras_on) {
            eprintln!("{e}");
            std::process::exit(2);
        }
        if cameras_on && let Err(e) = server::ensure_map(&rules) {
            // The map still works, on the plain ground.
            eprintln!("{e}");
        }
        match server::Server::start(&server_args, cameras_on, &rules) {
            Ok(s) => Arc::new(Mutex::new(Some(s))),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
    });
    if serve {
        println!("game server started ({}); its log is logs/towers/server.log", server_args.join(" "));
    }
    let seat = seat::Seat::connect(&addr, join);
    // A seat that commands is the team's ground station: it flies the team's drones itself.
    if matches!(join, Join::Command(_)) {
        station::start(seat.clone(), addr.rsplit_once(':').map_or("127.0.0.1", |(h, _)| h).to_string(), None);
        // Its advisors run beside it, and what they propose is listed in the ADVISOR panel.
        let advisor = arg("--advisor")
            .map_or(Ok(if expect { AdvisorChoice::None } else { AdvisorChoice::Lookahead }), |a| a.parse())
            .unwrap_or_else(|e: String| {
                eprintln!("--advisor: {e}");
                std::process::exit(2);
            });
        recreation_towers_ground::advisors::attend(seat.clone(), advisor);
    }
    // The pictures from the team's drones: the 3D view of the game is on the server's machine.
    let host = addr.rsplit_once(':').map_or("127.0.0.1", |(h, _)| h).to_string();
    let first_feed = arg("--cameras").and_then(|p| p.parse().ok()).unwrap_or(cameras::FIRST_PORT);
    let cameras = match join {
        Join::Command(t) | Join::Watch(t) if cameras_on => {
            cameras::Cameras::connect(&host, first_feed, t, recreation_towers::Rules::default().drones)
        }
        _ => cameras::Cameras::none(),
    };
    // The battlefield: the valley in 3D from the commander's camera, rendered by the same 3D view.
    let battlefield = match join {
        Join::Command(t) | Join::Watch(t) if cameras_on => {
            teleoperation_battlefield::Battlefield::connect(&host, first_feed, t.index())
        }
        _ => teleoperation_battlefield::Battlefield::none(),
    };

    let expect_config = expect.then(|| {
        let suite = args
            .iter()
            .position(|a| a == "--expect")
            .and_then(|i| args.get(i + 1))
            .filter(|a| !a.starts_with("--"))
            .map(PathBuf::from)
            .unwrap_or_else(|| place::Place::from_env().expectations());
        expect::Config {
            suite,
            only: arg("--only"),
            docs: arg("--docs").map(PathBuf::from),
            server: server.clone().unwrap(),
            server_args: server_args.clone(),
            cameras: cameras_on,
            rules,
        }
    });

    // The picture of the valley under the map, if it has been exported.
    let ground = ground::Ground::load(&server::map_dir(&rules)).map(Arc::new);
    let stop = server.clone();
    gpui_platform::application().run(move |cx: &mut App| {
        // The server (and its drones) stop with the app.
        cx.on_action(move |_: &Quit, cx| {
            if let Some(s) = &stop {
                s.lock().unwrap().take();
            }
            cx.quit()
        });
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.set_menus(vec![Menu::new("SIM001 Towers").items(vec![MenuItem::action("Quit", Quit)])]);
        let bounds = Bounds::centered(None, size(px(1400.0), px(900.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // Below this the map and the 340 px side column would not fit.
            window_min_size: Some(size(px(900.0), px(600.0))),
            titlebar: Some(TitlebarOptions {
                title: Some("SIM001 Towers".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            focus: true,
            ..Default::default()
        };
        let (seat, cameras, battlefield, ground) = (seat.clone(), cameras.clone(), battlefield.clone(), ground.clone());
        let opening = cx.open_window(options, |window, cx| {
            cx.new(|cx| ui::CommanderView::new(seat, cameras, battlefield, ground, window, cx))
        });
        cx.spawn(async move |cx| {
            let window = opening.await.expect("open the window");
            if let Some(config) = expect_config {
                cx.update(|cx| expect::start(cx, window, config));
            }
        })
        .detach();
        cx.activate(true);
    });
    drop(server);
    std::process::exit(expect::EXIT.load(std::sync::atomic::Ordering::SeqCst));
}

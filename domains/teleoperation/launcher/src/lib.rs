//! SIM001 launcher: set up your controllers, render the docs, and start the simulator on its own
//! or the whole ground station, with or without the ArduPilot flight controller.
//!
//!   cargo run --release                          (at the root: the root's own program, `sim001_launcher`)
//!   cargo run --release -- --expect --docs DIR   its acceptance tests (expectations/10-launcher)
//!
//! This crate is the launcher; the root package's `sim001_launcher` binary runs [`main`].

mod app;
mod controllers;
mod expect;
mod job;
mod snapshot;
mod theme;

use gpui::{
    App, AppContext, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds, WindowOptions, actions, px,
    size,
};
use std::path::PathBuf;

actions!(sim001_launcher, [Quit]);

const HELP: &str = "\
sim001_launcher [options]
  --expect [SUITE]   run the launcher's acceptance tests in SUITE (default the checkout's expectations/) against
                     this window, with a stand-in for each program it starts, and exit
  --only TEXT        with --expect: run only the tests whose title contains TEXT
  --docs DIR         with --expect: write the results and screenshots of the window to DIR
  --stand-in PROGRAM ARGS...   (for --expect) wait in place of PROGRAM until stopped
  -h, --help         this";

/// Runs the launcher, with the process's arguments (see the usage above).
pub fn main() {
    suite_budget::begin();
    // `--stand-in PROGRAM ARGS...`: what the tests start in place of a program (see job.rs). The
    // words after it are that program's, so it comes before the check of the launcher's own.
    let raw: Vec<String> = std::env::args().collect();
    if let Some(i) = raw.iter().position(|a| a == "--stand-in") {
        job::stand_in(&raw[i + 1..]);
    }
    let args = cli::args(HELP);
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    if args.iter().any(|a| a == "--expect") {
        // A data folder of the run's own (controls.cfg, the logs, the maps), and a stand-in for every
        // program. Before the first `job::layout()`, which reads SIM001_DATA once: the tests delete what is there.
        let data = std::env::temp_dir().join(format!("sim001_launcher_expect_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&data);
        // SAFETY: no other thread runs yet.
        unsafe { std::env::set_var("SIM001_DATA", &data) };
        // ...and real places of its own.
        // SAFETY: as above.
        unsafe { std::env::set_var("SIM001_MAPS", data.join("maps")) };
        job::use_stand_in(std::env::current_exe().expect("the launcher's own path"));
        assert_eq!(job::layout().data, data, "the tests must not touch the user's own files");
    }
    let expect_config = args.iter().position(|a| a == "--expect").map(|i| {
        let suite = args
            .get(i + 1)
            .filter(|a| !a.starts_with("--"))
            .map(PathBuf::from)
            .unwrap_or_else(|| job::layout().home.join("expectations"));
        expect::Config { suite, only: arg("--only"), docs: arg("--docs").map(PathBuf::from) }
    });
    gpui_platform::application().run(move |cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.set_menus(vec![Menu::new("SIM001 Launcher").items(vec![MenuItem::action("Quit", Quit)])]);
        let bounds = Bounds::centered(None, size(px(1100.0), px(840.0)), cx);
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Below this the panels would run off the window: the left column is 520 wide.
                window_min_size: Some(size(px(900.0), px(560.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("SIM001 Launcher".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                focus: true,
                ..Default::default()
            },
            |_, cx| cx.new(app::Launcher::new),
        );
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            let window = opening.await.expect("open launcher window");
            cx.update(|cx| {
                // Closing the launcher stops what it started.
                let view = window.entity(cx).ok();
                cx.on_app_quit(move |cx| {
                    if let Some(v) = &view {
                        v.update(cx, |l, _| l.shutdown());
                    }
                    async {}
                })
                .detach();
                if let Some(config) = expect_config {
                    expect::start(cx, window, config);
                }
            });
        })
        .detach();
        cx.activate(true);
    });
    std::process::exit(expect::EXIT.load(std::sync::atomic::Ordering::SeqCst));
}

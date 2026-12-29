//! `--expect [suite]`: runs the acceptance tests of "The launcher" (expectations/10-launcher)
//! against the live window, and with `--docs DIR` writes their results and screenshots there.
//!
//! The runner works on a thread of its own, through a driver that turns every call into a job for
//! the UI thread (polled between frames), as the console's and the commander app's do. Events are
//! real mouse events dispatched where the button was painted, so they take the path a click does.
//! States are read back from the launcher: its choices, the job it started (the command line is
//! the first line of the log) and what it read from controls.cfg.
//!
//! The launcher starts a stand-in of itself in place of each program (see `job::use_stand_in`),
//! and keeps controls.cfg in a data folder of the run's own (`SIM001_DATA`).

use crate::app::{self, HAND_FLOWN, Launcher, Pack, Step, Target, TowersPlace, TowersSeat};
use crate::job::layout;
use expectation_harness::{Acceptance, Driver, Need, Progress, RunOptions, Screenshot};
use expectation_model::{Event, Value, Variable};
use expectation_story::Status as TestStatus;
use gpui::{
    App, AppContext as _, Context, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, Window, WindowHandle,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use visualization_mappack::folders;

/// The process exit code once the run is over (0 when everything that could run passed).
pub static EXIT: AtomicI32 = AtomicI32::new(0);

pub struct Config {
    pub suite: PathBuf,
    pub only: Option<String>,
    pub docs: Option<PathBuf>,
}

type Job = Box<dyn FnOnce(&mut App, WindowHandle<Launcher>) + Send>;

/// The launcher polls its program four times a second, and repaints.
const SETTLE: Duration = Duration::from_millis(700);
const POLL: Duration = Duration::from_millis(250);
/// The log takes this long to slide up (its animation is 220 ms).
const SLIDE: Duration = Duration::from_millis(300);

const STATES: &[&str] = &[
    "the launcher step",
    "the launch target",
    "the flight controller choice",
    "the hand-flown plane choice",
    "the place choice",
    "the ray tracing choice",
    "the red team",
    "the drone cameras choice",
    "the Towers seat",
    "the Towers place choice",
    "the launch button",
    "the log",
    "the place pictures",
    "the program in the log",
    "the program",
    "the plane of the started sim",
    "the sticks of the started station",
    "the place of the started program",
    "the ray tracing of the started program",
    "the red team of the started game",
    "the drone cameras of the started game",
    "the seat of the started game",
    "the place of the started game",
    "the controls file",
    "the Berkeley map",
    "the progress bar",
];

/// The choices that only TOWERS shows.
const TOWERS_ONLY: &[&str] =
    &["the Towers seat", "the Towers place choice", "the red team", "the drone cameras choice"];

/// The states a Given can arrange.
const ARRANGED: &[&str] = &[
    "the launcher step",
    "the launch target",
    "the red team",
    "the drone cameras choice",
    "the Towers seat",
    "the Towers place choice",
    "the flight controller choice",
    "the hand-flown plane choice",
    "the place choice",
    "the ray tracing choice",
    "the launch button",
    "the log",
    "the place pictures",
    "the program in the log",
    "the program",
    "the controls file",
    "the Berkeley map",
    "the progress bar",
];

/// The choices a step can set.
const SETTABLE: &[&str] = &[
    "the launcher step",
    "the launch target",
    "the flight controller choice",
    "the hand-flown plane choice",
    "the place choice",
    "the ray tracing choice",
    "the red team",
    "the drone cameras choice",
    "the Towers seat",
    "the Towers place choice",
];

const EVENTS: &[&str] = &[
    "the launcher starts",
    "the pilot goes to the next step",
    "the pilot goes back a step",
    "the pilot launches",
    "the pilot stops the program",
    "the pilot sets up the controller",
    "the radio wizard saves controls.cfg and closes",
    "the pilot renders the docs",
    "the pilot closes the log",
    "the pilot opens the log",
    "the map download finishes",
    "the map server stops for good",
];

fn is(v: &str, subject: &str) -> bool {
    v.eq_ignore_ascii_case(subject)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// A left click at `at`, as the platform would deliver it.
fn click(window: &mut Window, cx: &mut App, at: Point<Pixels>) {
    let modifiers = Modifiers::default();
    let mut send = |e: PlatformInput| {
        let _ = window.dispatch_event(e, cx);
    };
    send(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers }));
    send(PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers,
        click_count: 1,
        first_mouse: false,
    }));
    send(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at, modifiers, click_count: 1 }));
}

/// What the launcher shows now, read on the UI thread.
#[derive(Clone)]
struct Seen {
    step: Step,
    target: Target,
    flight_controller: bool,
    hand_flown: &'static str,
    map: Option<String>,
    scene: &'static str,
    raytrace: bool,
    red_computer: bool,
    cameras: bool,
    seat: TowersSeat,
    towers_place: TowersPlace,
    busy: bool,
    log_open: bool,
    /// The pictures on the PLACE step, by name.
    places: Vec<String>,
    /// The job's title, command line and whether it still runs.
    job: Option<(String, String, bool)>,
    mapped: bool,
    /// Whether Berkeley can be flown.
    berkeley: Pack,
    progress: bool,
}

impl Seen {
    fn of(l: &Launcher) -> Seen {
        Seen {
            step: l.step,
            target: l.choices.target,
            flight_controller: l.choices.flight_controller,
            hand_flown: l.choices.hand_flown,
            map: l.choices.map.clone(),
            scene: l.choices.scene_flown(),
            raytrace: l.choices.raytrace,
            red_computer: l.choices.red_computer,
            cameras: l.choices.cameras,
            seat: l.choices.seat,
            towers_place: l.choices.towers_place,
            busy: l.busy(),
            job: l.job.as_ref().map(|j| (j.title.clone(), j.command(), j.running())),
            mapped: l.mapping.exists,
            berkeley: l.pack("berkeley"),
            progress: l.job.as_ref().is_some_and(|j| j.progress().is_some()),
            log_open: l.log_open,
            places: l.place_tiles().into_iter().map(|t| t.name).collect(),
        }
    }

    fn command(&self) -> &str {
        self.job.as_ref().map_or("", |(_, c, _)| c.as_str())
    }

    /// The command line's words.
    fn has(&self, words: &str) -> bool {
        format!(" {} ", self.command()).contains(&format!(" {words} "))
    }

    fn read(&self, subject: &str) -> Result<Value, String> {
        let s = |v: &str| Ok(Value::from(v));
        match subject.to_lowercase().as_str() {
            "the launcher step" => s(self.step.name(self.target)),
            "the launch target" => s(match self.target {
                Target::Sim => "FLY",
                Target::Station => "GROUND STATION",
                Target::Towers => "TOWERS",
            }),
            "the red team" => s(if self.red_computer { "COMPUTER" } else { "NOBODY" }),
            "the towers seat" => s(match self.seat {
                TowersSeat::Commander => "COMMANDER",
                TowersSeat::Pilot => "PILOT",
                TowersSeat::Spectator => "SPECTATOR",
            }),
            "the seat of the started game" => s(if self.has("--fly blue:2") {
                "the pilot of the second Blue drone"
            } else if self.has("--spectate") {
                "a spectator"
            } else if self.has("--serve") {
                "the commander of Blue"
            } else {
                return Err(format!("the started program is not the Towers app: {}", self.command()));
            }),
            "the towers place choice" => s(self.towers_place.name()),
            "the place of the started game" => {
                if !self.has("--serve") && !self.has("--fly blue:2") {
                    return Err(format!("the started program is not the Towers app: {}", self.command()));
                }
                s(if self.has("--place alpine-winter") {
                    "the Alpine Valley in winter"
                } else if self.has("--place alpine") {
                    "the Alpine Valley"
                } else if self.has("--place") {
                    return Err(format!("the Towers app was started in another place: {}", self.command()));
                } else {
                    "the valley of Towers"
                })
            }
            "the drone cameras choice" => s(if self.cameras { "on" } else { "off" }),
            "the flight controller choice" => {
                s(if self.flight_controller { "WITH ARDUPILOT" } else { "WITHOUT ARDUPILOT" })
            }
            "the hand-flown plane choice" => {
                s(HAND_FLOWN.iter().find(|(id, ..)| *id == self.hand_flown).map_or("none", |(_, name, _)| *name))
            }
            "the place choice" => Ok(Value::from(match (&self.map, self.scene) {
                (Some(m), _) => m.to_uppercase(),
                (None, "winter") => "ALPINE WINTER".into(),
                (None, "clubhouse") => "ALPINE CLUBHOUSE".into(),
                (None, _) => "ALPINE VALLEY".into(),
            })),
            "the ray tracing choice" => s(if self.raytrace { "on" } else { "off" }),
            "the launch button" => s(if self.busy { "STOP" } else { "LAUNCH" }),
            "the log" => s(if self.log_open { "open" } else { "closed" }),
            "the place pictures" => s(match self.places.as_slice() {
                p if p.first().is_some_and(|n| n == "THE VALLEY OF TOWERS")
                    && p.iter().map(String::as_str).eq(TowersPlace::ALL.map(TowersPlace::name)) =>
                {
                    "the places of Towers"
                }
                p if p.iter().any(|n| n == "ALPINE VALLEY") => "the places",
                p => return Err(format!("the pictures on the PLACE step are {}", p.join(", "))),
            }),
            "the program in the log" => s(match self.job.as_ref().map(|(t, _, _)| t.as_str()) {
                None => "nothing",
                Some(t) if t.starts_with("Simulator") => "the simulator",
                Some(t) if t.starts_with("Ground station") => "the ground station",
                Some(t) if t.starts_with("Towers") => "the Towers game",
                Some("Controller setup") => "the radio wizard",
                Some("Render the docs") => "the manual build",
                Some(t) if t.starts_with("Map of") => "the map download",
                Some(t) => return Err(format!("the log names {t}")),
            }),
            "the program" => s(match &self.job {
                None => "idle",
                Some((_, _, true)) => "running",
                Some(_) => "stopped",
            }),
            "the plane of the started sim" => s(if self.has("--aircraft t1s-vtol") {
                "the T1-S VTOL"
            } else if self.has("--aircraft t1s-ranger") {
                "the T1-S Ranger"
            } else if self.has("--aircraft air65") {
                "the Air65 II"
            } else if self.has("--aircraft seeker3-betaflight") {
                "the Seeker 3 on Betaflight"
            } else {
                "none"
            }),
            "the sticks of the started station" => {
                if !self.has("--station") {
                    return Err(format!("the started program is not the station: {}", self.command()));
                }
                s(if self.has("--direct") { "direct" } else { "through ArduPilot" })
            }
            "the place of the started program" => s(if self.has("--map cypress") {
                "Cypress"
            } else if self.has("--map berkeley") {
                "Berkeley"
            } else if self.has("--scene clubhouse") {
                "the Alpine Clubhouse"
            } else if self.has("--scene winter") {
                "the Alpine Valley in winter"
            } else {
                "the Alpine Valley"
            }),
            "the red team of the started game" => {
                if !self.has("--serve") {
                    return Err(format!("the started program is not the Towers app: {}", self.command()));
                }
                s(if self.has("nobody") { "nobody" } else { "the computer" })
            }
            "the drone cameras of the started game" => s(if self.has("--no-cameras") { "off" } else { "on" }),
            "the ray tracing of the started program" => s(if self.has("--raytrace") { "on" } else { "off" }),
            "the controls file" => s(if self.mapped { "mapped" } else { "missing" }),
            "the berkeley map" => s(match self.berkeley {
                Pack::Missing => "missing",
                Pack::Downloading => "downloading",
                Pack::Ready => "downloaded",
            }),
            "the progress bar" => s(if self.progress { "shown" } else { "hidden" }),
            other => Err(format!("can't observe {other}")),
        }
    }
}

struct LauncherDriver {
    tx: Sender<Job>,
}

impl LauncherDriver {
    /// Runs `f` on the UI thread, with the launcher, and returns what it returns.
    fn call<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Launcher, &mut Window, &mut Context<Launcher>) -> T + Send + 'static,
    ) -> Result<T, String> {
        let (tx, rx) = channel();
        let job: Job = Box::new(move |cx, app| {
            let _ = app.update(cx, |v, w, cx| tx.send(f(v, w, cx)));
        });
        self.tx.send(job).map_err(|_| "the launcher has quit".to_string())?;
        rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "the launcher did not answer".to_string())
    }

    /// Runs `f` on the UI thread with the window but not the view: a click dispatched here reaches
    /// the view's handlers, which update it.
    fn with_window<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Window, &mut App) -> T + Send + 'static,
    ) -> Result<T, String> {
        let (tx, rx) = channel();
        let job: Job = Box::new(move |cx, app| {
            let _ = cx.update_window(app.into(), |_, w, cx| tx.send(f(w, cx)));
        });
        self.tx.send(job).map_err(|_| "the launcher has quit".to_string())?;
        rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "the launcher did not answer".to_string())
    }

    fn seen(&self) -> Result<Seen, String> {
        self.call(|l, _, _| Seen::of(l))
    }

    /// Clicks the button with this id where it is painted, and lets the window repaint. The window
    /// is drawn first: a button that has just appeared (STOP after LAUNCH) is only painted on the
    /// next frame, and a window the system doesn't show (the screen locked or asleep, or the window
    /// covered) gets no frames at all, so a click would land on the frame before. (GPUI draws a
    /// dirty window before a key press the same way.)
    fn click_button(&self, id: String) -> Result<(), String> {
        self.with_window(move |w, cx| {
            w.draw(cx).clear(cx);
            let b = app::button_bounds(&id).ok_or_else(|| format!("the {id} button isn't on screen"))?;
            click(w, cx, b.center());
            Ok::<(), String>(())
        })??;
        std::thread::sleep(Duration::from_millis(150));
        Ok(())
    }

    /// Clicks a button of `step`, which is opened first if the launcher shows another: the way a
    /// person goes there, by its name along the top of the window.
    fn click_on(&self, step: Step, id: &str) -> Result<(), String> {
        self.go_to(step)?;
        self.click_button(id.into())
    }

    fn go_to(&self, step: Step) -> Result<(), String> {
        if self.seen()?.step == step {
            return Ok(());
        }
        self.click_button(step.id().into())?;
        self.until(&format!("the step {step:?}"), |s| s.step == step)
    }

    /// Lets the log slide up. The slide starts when it is first drawn, and a window that is covered gets
    /// no frames: without a draw here the log would still be at the bottom at the next click.
    fn slide(&self) -> Result<(), String> {
        self.with_window(|w, cx| w.draw(cx).clear(cx))?;
        std::thread::sleep(SLIDE);
        self.with_window(|w, cx| w.draw(cx).clear(cx))
    }

    /// Waits until `done` holds of what the launcher shows.
    fn until(&self, what: &str, done: impl Fn(&Seen) -> bool) -> Result<(), String> {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if done(&self.seen()?) {
                return Ok(());
            }
            if Instant::now() > end {
                return Err(format!("timed out waiting for {what}"));
            }
            std::thread::sleep(POLL);
        }
    }

    fn controls_cfg() -> PathBuf {
        layout().data.join("controls.cfg")
    }

    /// The radio wizard's controls.cfg: the example's mapping, a TX15 in joystick mode.
    fn write_controls() -> Result<(), String> {
        std::fs::copy(layout().home.join("controls.cfg.example"), Self::controls_cfg())
            .map(|_| ())
            .map_err(|e| format!("couldn't write controls.cfg: {e}"))
    }

    /// The pack of `name` there or not, with nothing downloading.
    fn put_map(&self, name: &'static str, there: bool) -> Result<(), String> {
        self.call(move |l, _, cx| {
            l.stop_fetch();
            let put = Self::write_map(name, there);
            l.look_for_places();
            cx.notify();
            put
        })?
    }

    /// The pack of `name` as `mapbuild` leaves it (only what says that it is there), or no pack.
    fn write_map(name: &str, there: bool) -> Result<(), String> {
        let pack = folders::pack_dir(name);
        let _ = std::fs::remove_dir_all(&pack);
        if !there {
            return Ok(());
        }
        let stamp =
            visualization_mappack::source_stamp(&layout().home.join("maps"), name).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&pack)
            .and_then(|()| {
                std::fs::write(pack.join(visualization_mappack::PackMeta::FILE), format!("source={stamp}\n"))
            })
            .map_err(|e| format!("couldn't write the map of {name}: {e}"))
    }

    /// Ends the program that runs, as when it ends by itself with an error.
    fn end_program(&self) -> Result<(), String> {
        let pid = self.call(|l, _, _| l.job.as_ref().filter(|j| j.running()).map(|j| j.pid()))?;
        let pid = pid.ok_or("no program runs")?;
        #[cfg(unix)]
        unsafe {
            libc::kill(pid as i32, libc::SIGTERM);
        }
        self.until("the program to end", |s| s.job.as_ref().is_some_and(|(_, _, running)| !running))
    }

    fn choose(&mut self, var: &Variable, value: &Value) -> Result<(), String> {
        let want = text(value);
        // TOWERS's own choices are on screen only with TOWERS picked: a start that is not TOWERS
        // sets them there and goes back.
        let seen = self.seen()?;
        if TOWERS_ONLY.iter().any(|s| is(s, &var.subject)) && seen.target != Target::Towers {
            if seen.read(&var.subject).is_ok_and(|v| text(&v) == want) {
                return Ok(());
            }
            let back = Value::from(match seen.target {
                Target::Sim => "FLY",
                Target::Station => "GROUND STATION",
                Target::Towers => "TOWERS",
            });
            let target = Variable { subject: "the launch target".into(), ..var.clone() };
            self.choose(&target, &Value::from("TOWERS"))?;
            self.choose(var, value)?;
            return self.choose(&target, &back);
        }
        // The hand-flown planes are on screen only with FLY and WITHOUT ARDUPILOT: what a plain start
        // needs is there already.
        if is("the hand-flown plane choice", &var.subject) && seen.read(&var.subject).is_ok_and(|v| text(&v) == want) {
            return Ok(());
        }
        let (step, id) = match var.subject.to_lowercase().as_str() {
            "the launcher step" => {
                let step = Step::ALL
                    .into_iter()
                    .find(|s| [Target::Sim, Target::Towers].into_iter().any(|t| s.name(t) == want));
                return self.go_to(step.ok_or_else(|| format!("the launcher has no step called {want}"))?);
            }
            "the launch target" => (
                Step::Mode,
                match want.as_str() {
                    "FLY" => "t-sim",
                    "TOWERS" => "t-towers",
                    _ => "t-station",
                }
                .to_string(),
            ),
            "the red team" => (Step::Craft, if want == "COMPUTER" { "red-computer" } else { "red-nobody" }.to_string()),
            "the towers seat" => (Step::Craft, format!("seat-{}", want.to_lowercase())),
            "the drone cameras choice" => {
                if self.seen()?.cameras == (want == "on") {
                    return Ok(());
                }
                (Step::Craft, "cams".to_string())
            }
            "the flight controller choice" => {
                (Step::Craft, if want == "WITH ARDUPILOT" { "fc-on" } else { "fc-off" }.to_string())
            }
            "the hand-flown plane choice" => match HAND_FLOWN.iter().find(|(_, name, _)| *name == want) {
                Some((_, _, button)) => (Step::Craft, button.to_string()),
                None => return Err(format!("the launcher has no plane called {want}")),
            },
            "the towers place choice" => match TowersPlace::ALL.into_iter().find(|p| p.name() == want) {
                Some(p) => (Step::Place, p.id().to_string()),
                None => return Err(format!("no place of Towers is called {want}")),
            },
            "the place choice" if want == "ALPINE VALLEY" => (Step::Place, "map-none".to_string()),
            "the place choice" if want == "ALPINE WINTER" => (Step::Place, "scene-winter".to_string()),
            "the place choice" if want == "ALPINE CLUBHOUSE" => (Step::Place, "scene-clubhouse".to_string()),
            "the place choice" => (Step::Place, format!("map-{}", want.to_lowercase())),
            "the ray tracing choice" => {
                if self.seen()?.raytrace == (want == "on") {
                    return Ok(());
                }
                (Step::Ready, "rt".to_string())
            }
            s => return Err(format!("the launcher can't set {s}")),
        };
        self.click_on(step, &id)?;
        let subject = var.subject.clone();
        self.until(&format!("{subject} to be {want}"), |s| s.read(&subject).is_ok_and(|v| text(&v) == want))
    }
}

impl Driver for LauncherDriver {
    fn reset(&mut self) -> Result<(), String> {
        let _ = std::fs::remove_file(Self::controls_cfg());
        self.call(|l, _, cx| {
            l.reset();
            cx.notify();
        })?;
        self.put_map("berkeley", false)?;
        self.put_map("cypress", true)?;
        std::thread::sleep(SETTLE);
        Ok(())
    }

    fn arrange(&mut self, var: &Variable, value: &Value) -> Result<(), String> {
        let subject = var.subject.to_lowercase();
        let want = text(value);
        match subject.as_str() {
            "the launcher step" => self.choose(var, value),
            // A choice is on a step of its own: the start's step is shown again after it.
            s if SETTABLE.iter().any(|x| is(x, s)) => {
                let now = self.seen()?;
                if now.read(&subject).is_ok_and(|v| text(&v) == want) {
                    return Ok(());
                }
                self.choose(var, value)?;
                self.go_to(now.step)
            }
            "the log" => {
                if self.seen()?.log_open == (want == "open") {
                    return Ok(());
                }
                self.click_button(if want == "open" { "log-open" } else { "log-close" }.into())?;
                self.until(&format!("the log to be {want}"), |s| s.log_open == (want == "open"))
            }
            // What a fresh launcher shows (GROUND STATION offers the places).
            "the place pictures" => {
                let seen = self.seen()?.read(&subject)?;
                if text(&seen) == want {
                    Ok(())
                } else {
                    Err(format!("the launcher can't arrange that the place pictures are {want}"))
                }
            }
            "the controls file" => {
                if want == "mapped" {
                    Self::write_controls()?;
                } else {
                    let _ = std::fs::remove_file(Self::controls_cfg());
                }
                self.call(|l, _, cx| {
                    l.mapping = crate::controllers::mapping();
                    cx.notify();
                })
            }
            "the berkeley map" => {
                self.put_map("berkeley", want == "downloaded")?;
                if want == "downloading" {
                    self.call(|l, _, _| l.fetch_places())?;
                }
                self.until(&format!("the Berkeley map to be {want}"), |s| {
                    s.read("the Berkeley map").is_ok_and(|v| text(&v) == want)
                })
            }
            // What runs: a fresh launcher runs nothing; a program is started as a person would.
            "the program" | "the program in the log" | "the launch button" | "the progress bar" => {
                let now = self.seen()?;
                if now.read(&subject).is_ok_and(|v| text(&v) == want) {
                    return Ok(());
                }
                let button = match (subject.as_str(), want.as_str()) {
                    ("the program", "running") | ("the launch button", "STOP") => "launch",
                    ("the program in the log", "the map download") | ("the progress bar", "shown") => "launch",
                    ("the program in the log", "the radio wizard") => "calibrate",
                    ("the program in the log", "the manual build") => "render",
                    _ => return Err(format!("the launcher can't arrange that {subject} is {want}")),
                };
                // LAUNCH downloads the map of the place that is picked.
                let download = want == "the map download" || (subject == "the progress bar" && want == "shown");
                if download && now.map.as_deref() != Some("berkeley") {
                    self.click_on(Step::Place, "map-berkeley")?;
                }
                if now.busy {
                    return Err(format!("a program already runs, so {button} can't start another"));
                }
                if button == "render" { self.click_button(button.into()) } else { self.click_on(Step::Ready, button) }?;
                self.slide()?;
                self.until(&format!("{subject} to be {want}"), |s| s.read(&subject).is_ok_and(|v| text(&v) == want))?;
                self.go_to(now.step)
            }
            s => Err(format!("the launcher can't arrange {s}")),
        }
    }

    fn set(&mut self, var: &Variable, value: &Value) -> Result<(), String> {
        self.choose(var, value)
    }

    fn perform(&mut self, event: &Event) -> Result<(), String> {
        match event.text.to_lowercase().as_str() {
            // What the launcher does as it opens its window (`Launcher::new`).
            "the launcher starts" => self.call(|l, _, _| l.fetch_places()),
            // The log slides up as the program starts: let it, before the screenshot.
            "the pilot goes to the next step" => self.click_button("next".into()),
            "the pilot goes back a step" => self.click_button("back".into()),
            "the pilot launches" => self.click_on(Step::Ready, "launch").and_then(|()| self.slide()),
            // A program that does not leave on Ctrl-C is ended after 3 s (`Job::poll`).
            "the pilot stops the program" => {
                self.click_on(Step::Ready, "stop")?;
                self.until("the program to stop", |s| !s.busy)
            }
            "the pilot sets up the controller" => self.click_on(Step::Ready, "calibrate"),
            "the pilot renders the docs" => self.click_button("render".into()),
            "the pilot closes the log" => self.click_button("log-close".into()),
            "the pilot opens the log" => self.click_button("log-open".into()).and_then(|()| self.slide()),
            "the radio wizard saves controls.cfg and closes" => {
                Self::write_controls()?;
                // The sim closes: the stand-in ends as the sim does when its window is closed.
                self.end_program()
            }
            // The stand-in ends when the pack is there, as `mapbuild` does (see `job::stand_in`).
            "the map download finishes" => {
                Self::write_map("berkeley", true)?;
                self.until("the program after the download", |s| {
                    s.busy && s.job.as_ref().is_some_and(|(title, ..)| !title.starts_with("Map of"))
                })
            }
            "the map server stops for good" => self.end_program(),
            e => Err(format!("the launcher can't make {e} happen")),
        }
    }

    fn observe(&mut self, var: &Variable) -> Result<Value, String> {
        self.seen()?.read(&var.subject)
    }

    fn settle(&mut self) {
        std::thread::sleep(SETTLE);
    }

    fn advance(&mut self) -> Progress {
        std::thread::sleep(POLL);
        Progress::Advanced
    }

    /// The launcher's window as the system draws it.
    fn screenshot(&mut self) -> Result<Option<Screenshot>, String> {
        Ok(self.with_window(crate::snapshot::window_jpeg)?.map(Screenshot::jpeg))
    }

    fn supports(&self, need: Need<'_>) -> bool {
        let listed = |list: &[&str], v: &Variable| list.iter().any(|s| is(s, &v.subject));
        match need {
            Need::Observe(v) => listed(STATES, v),
            Need::Arrange(v) => listed(ARRANGED, v),
            Need::Set(v) => listed(SETTABLE, v),
            Need::Perform(e) => EVENTS.iter().any(|s| is(&e.text, s)),
        }
    }
}

/// Loads the suite, then runs the section's tests on a thread of their own and quits.
pub fn start(cx: &mut App, window: WindowHandle<Launcher>, config: Config) {
    let Config { suite, only, docs } = config;
    let mut acceptance = match Acceptance::load_for(&suite, "desktop") {
        Ok(a) => a.with_coverage(),
        Err(e) => {
            eprint!("{e}");
            // The launcher has started its download already.
            let _ = window.update(cx, |l, _, _| l.shutdown());
            std::process::exit(1);
        }
    };
    let section = acceptance.suite.sections.iter().find(|s| s.slug == "launcher").map(|s| s.id);
    let ours = section.map(|s| acceptance.suite.subtree(s)).unwrap_or_default();
    acceptance.plans.retain(|p| ours.contains(&p.section));
    if let Some(only) = &only {
        let only = only.to_lowercase();
        acceptance.plans.retain(|p| p.title.to_lowercase().contains(&only));
    }
    let (tx, rx) = channel::<Job>();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(5)).await;
            while let Ok(job) = rx.try_recv() {
                cx.update(|cx| job(cx, window));
            }
        }
    })
    .detach();
    std::thread::spawn(move || {
        let mut driver = LauncherDriver { tx };
        // The window paints once before the first click.
        std::thread::sleep(Duration::from_secs(1));
        println!("expect: {} tests of the launcher", acceptance.plans.len());
        let opts = RunOptions { docs_dir: docs.clone(), patience: 20, share_starts: false, ..Default::default() };
        let mut report = expectation_story::Report::default();
        let suite_time = suite_budget::Budget::from_env();
        for plan in &acceptance.plans {
            let began = Instant::now();
            let r = if suite_time.spent() {
                suite_time.ran_out(&acceptance.suite, plan, &driver)
            } else {
                expectation_harness::run(&acceptance.suite, std::slice::from_ref(plan), &mut driver, &opts)
                    .results
                    .remove(0)
            };
            match r.status {
                TestStatus::Passed => println!("expect: ✓ {} ({:.0} s)", plan.title, began.elapsed().as_secs_f32()),
                _ => println!("expect: ✗ {} {:?} ({:.0} s)", plan.title, r.status, began.elapsed().as_secs_f32()),
            }
            report.results.push(r);
        }
        if let Some(dir) = &docs {
            // Saved as the launcher's results, and merged with the other runners' when the manual is written.
            match acceptance.publish(dir, "launcher", &report) {
                Ok(_) => println!("expect: wrote the results to {}", dir.display()),
                Err(e) => eprintln!("expect: couldn't write the results to {}: {e}", dir.display()),
            }
        }
        if !report.passed() {
            eprint!("{}", report.failures(&acceptance.suite, &acceptance.plans));
            EXIT.store(1, Ordering::SeqCst);
        }
        let _ = driver.call(|l, _, cx| {
            l.shutdown();
            cx.quit()
        });
    });
}

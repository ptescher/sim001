//! The launcher window: one LAUNCH screen in the console's bezel. Three cards pick what to start
//! (FLY, GROUND STATION, TOWERS); under them are that card's choices, a picture of each place,
//! the controller line and LAUNCH. The log slides up over the screen when a program starts, and
//! the line along the bottom of the window shows its state when the log is down.

use crate::controllers::{self, Device, Mapping, SerialRadio};
use crate::job::{Job, layout};
use crate::theme::*;
use gpui::{
    Animation, AnimationExt, Bounds, Context, Div, Image, ImageFormat, IntoElement, ObjectFit, Pixels, Render,
    SharedString, Stateful, StyledImage, Window, canvas, div, ease_out_quint, img, prelude::*, px, relative,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use teleoperation_core::debug::{self, Level, LogFile};
use visualization_mappack::{PackState, folders};

thread_local! {
    /// Where each button was last painted, by id, so `--expect` can click it the way a person
    /// would. Written while painting, read between frames; both on the UI thread.
    static BUTTONS: RefCell<HashMap<SharedString, Bounds<Pixels>>> = RefCell::new(HashMap::new());
    /// How tall each row of buttons wants to be at its current width, by id (see [`Launcher::fit`]).
    static ROWS: RefCell<HashMap<&'static str, f32>> = RefCell::new(HashMap::new());
}

/// The height of one line of buttons: a row that wants more than this is cut to it, behind MORE.
const ROW_H: f32 = 34.0;

/// Where the button with this id is on screen now, if it is.
pub fn button_bounds(id: &str) -> Option<Bounds<Pixels>> {
    BUTTONS.with(|b| b.borrow().get(id).copied())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// The simulator alone.
    Sim,
    /// The sim, ArduPilot and the ground control console together.
    Station,
    /// A game of Towers: the commander app, which starts the game server and its drones.
    Towers,
}

/// What the LAUNCH screen is set to, and the command lines that follow from it.
#[derive(Clone)]
pub struct Choices {
    pub target: Target,
    /// With the ArduPilot flight controller (the T1-S VTOL) or without (the plain Ranger / sticks direct).
    pub flight_controller: bool,
    /// The plane flown with ArduPilot (one of [`PLANES`]).
    pub plane: &'static str,
    /// The plane that the sim flies without ArduPilot (one of [`HAND_FLOWN`]).
    pub hand_flown: &'static str,
    pub raytrace: bool,
    pub fullscreen: bool,
    /// Skip rebuilding before the start.
    pub no_build: bool,
    /// `None` is the Alpine Valley.
    pub map: Option<String>,
    /// Without a map: the Alpine Valley in summer (`valley`) or in winter (`winter`), or indoors in
    /// its clubhouse (`clubhouse`, see [`Choices::scene_flown`]): the sim's `--scene`.
    pub scene: &'static str,
    /// Station only: the TX15 on its serial line carries the sticks, telemetry and MAVLink.
    pub use_serial: bool,
    pub serial: Vec<SerialRadio>,
    /// Towers: the computer commands Red (else nobody does: a practice game).
    pub red_computer: bool,
    /// Towers: the 3D view of the game, and the pictures from the drones' cameras.
    pub cameras: bool,
    /// Towers: your seat.
    pub seat: TowersSeat,
    /// Towers: where the game is played.
    pub towers_place: TowersPlace,
}

/// Towers: the seat you take in the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TowersSeat {
    /// The commander app: you command Blue.
    Commander,
    /// The cockpit of the second Blue drone, in a game of two computer commanders.
    Pilot,
    /// The whole game of two computer commanders, with no fog.
    Spectator,
}

/// Towers: where the game is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TowersPlace {
    /// The valley made for the game.
    Valley,
    /// The Alpine Valley, in summer.
    Alpine,
    /// The Alpine Valley, in winter.
    AlpineWinter,
}

impl TowersPlace {
    pub const ALL: [TowersPlace; 3] = [TowersPlace::Valley, TowersPlace::Alpine, TowersPlace::AlpineWinter];

    /// Its name under Place.
    pub fn name(self) -> &'static str {
        match self {
            TowersPlace::Valley => "THE VALLEY OF TOWERS",
            TowersPlace::Alpine => "ALPINE VALLEY",
            TowersPlace::AlpineWinter => "ALPINE WINTER",
        }
    }

    /// Its picture's id under Place.
    pub fn id(self) -> &'static str {
        match self {
            TowersPlace::Valley => "place-towers",
            TowersPlace::Alpine => "towers-alpine",
            TowersPlace::AlpineWinter => "towers-winter",
        }
    }

    /// The commander app's `--place` (none for the valley of Towers, the app's own default).
    fn arg(self) -> Option<&'static str> {
        match self {
            TowersPlace::Valley => None,
            TowersPlace::Alpine => Some("alpine"),
            TowersPlace::AlpineWinter => Some("alpine-winter"),
        }
    }
}

/// The planes with a flight controller that the sim can fly, by `--aircraft` id and name.
pub const PLANES: [(&str, &str, &str); 3] = [
    ("t1s-vtol", "T1-S VTOL", "plane-t1s-vtol"),
    ("t2-cruza", "T2 CRUZA (HEAVY)", "plane-t2-cruza"),
    ("seeker3", "SEEKER 3 (LIGHT QUAD)", "plane-seeker3"),
];

/// The planes that the sim flies without ArduPilot, by `--aircraft` id, name and button.
pub const HAND_FLOWN: [(&str, &str, &str); 3] = [
    ("t1s-ranger", "T1-S RANGER", "plane-t1s-ranger"),
    ("air65", "AIR65 II (WHOOP)", "plane-air65"),
    ("seeker3-betaflight", "SEEKER 3 (BETAFLIGHT)", "plane-seeker3-betaflight"),
];

impl Default for Choices {
    /// What the launcher opens on: the station with ArduPilot, in the Alpine Valley.
    fn default() -> Choices {
        Choices {
            target: Target::Station,
            flight_controller: true,
            plane: PLANES[0].0,
            hand_flown: HAND_FLOWN[0].0,
            raytrace: false,
            fullscreen: false,
            no_build: false,
            map: None,
            scene: "valley",
            use_serial: true,
            serial: vec![],
            red_computer: true,
            cameras: true,
            seat: TowersSeat::Commander,
            towers_place: TowersPlace::Valley,
        }
    }
}

impl Choices {
    /// Where to fly: a real place's map, or the Alpine Valley's scene (none for the plain valley).
    fn place_args(&self) -> Vec<String> {
        match &self.map {
            Some(m) => vec!["--map".into(), m.clone()],
            None if self.scene_flown() != "valley" => vec!["--scene".into(), self.scene_flown().into()],
            None => vec![],
        }
    }

    /// Whether the picked plane can fly indoors: a small quadcopter that the sim flies by itself.
    pub fn flies_indoors(&self) -> bool {
        let small = matches!(self.hand_flown, "air65" | "seeker3-betaflight");
        self.target == Target::Sim && !self.flight_controller && small
    }

    /// The scene to fly in: with a plane that does not fly indoors, the clubhouse's valley.
    pub fn scene_flown(&self) -> &'static str {
        if self.scene == "clubhouse" && !self.flies_indoors() { "winter" } else { self.scene }
    }

    /// The real place whose map the program needs. Towers has places of its own.
    pub fn map_needed(&self) -> Option<&str> {
        self.map.as_deref().filter(|_| self.target != Target::Towers)
    }

    /// The sim's own arguments.
    pub fn sim_args(&self) -> Vec<String> {
        let mut a: Vec<String> = vec![];
        a.push("--aircraft".into());
        a.push(if self.flight_controller { self.plane } else { self.hand_flown }.into());
        a.extend(self.place_args());
        if self.raytrace {
            a.push("--raytrace".into());
        }
        if self.fullscreen {
            a.push("--fullscreen".into());
        }
        // A radio on its serial line is not a joystick: the sim's flight computer reads its sticks
        // from the line (CRSF) and sends them to ArduPilot.
        if let Some(r) = self.serial_radio() {
            a.extend(["--flight-computer".into(), r.path.clone()]);
        }
        a
    }

    /// The console's `--station`; without the flight controller the sticks fly the plane
    /// through the sim's own modes and ArduPilot only watches (`--direct`). A bundle has nothing
    /// to build.
    pub fn station_args(&self, bundled: bool) -> Vec<String> {
        let mut a: Vec<String> = vec!["--station".into()];
        a.extend(self.place_args());
        if self.raytrace {
            a.push("--raytrace".into());
        }
        if !self.flight_controller {
            a.push("--direct".into());
        } else if self.plane != PLANES[0].0 {
            a.extend(["--aircraft".into(), self.plane.into()]);
        }
        if let Some(r) = self.serial_radio() {
            a.extend(["--tx15-serial".into(), r.path.clone()]);
        }
        if self.no_build || bundled {
            a.push("--no-build".into());
        }
        a
    }

    /// The commander app's: a game of your own, with Blue yours; or the cockpit of the second Blue
    /// drone, or the whole game, in a game of two computer commanders. Then where it is played.
    pub fn towers_args(&self) -> Vec<String> {
        let mut a: Vec<String> = match self.seat {
            TowersSeat::Pilot => vec!["--fly".into(), "blue:2".into()],
            TowersSeat::Spectator => ["--serve", "--spectate", "--no-cameras"].map(String::from).into(),
            TowersSeat::Commander => {
                let mut a: Vec<String> = vec!["--serve".into()];
                if !self.red_computer {
                    a.extend(["--red".into(), "nobody".into()]);
                }
                if !self.cameras {
                    a.push("--no-cameras".into());
                }
                a
            }
        };
        if let Some(r) = self.serial_radio() {
            a.extend(["--tx15-serial".into(), r.path.clone()]);
        }
        if let Some(place) = self.towers_place.arg() {
            a.extend(["--place".into(), place.into()]);
        }
        a
    }

    /// The autopilot that will fly, and whether it is built.
    fn flight_software(&self, arduplane: bool, betaflight: bool) -> (bool, &'static str) {
        let quad = self.target == Target::Sim && !self.flight_controller && self.hand_flown != "t1s-ranger";
        match (quad, betaflight, arduplane) {
            (true, true, _) => (true, "Betaflight built"),
            (true, false, _) => {
                (false, "Betaflight not built (betaflight/build_native.sh): the sim uses a small one of its own")
            }
            (false, _, true) => (true, "ArduPlane built"),
            (false, _, false) => (false, "No native ArduPlane: the station runs it in Docker"),
        }
    }

    /// Someone flies with sticks: everywhere but in the commander's and the spectator's seats of Towers.
    pub fn takes_serial(&self) -> bool {
        self.target != Target::Towers || self.seat == TowersSeat::Pilot
    }

    /// The TX15 that flies on its serial line, if one is plugged in and chosen.
    pub fn serial_radio(&self) -> Option<&SerialRadio> {
        if !self.use_serial || !self.takes_serial() {
            return None;
        }
        self.serial.iter().find(|r| r.radio)
    }

    /// The title of what LAUNCH starts, for the log.
    pub fn title(&self) -> &'static str {
        match (self.target, self.flight_controller) {
            (Target::Towers, _) => match self.seat {
                TowersSeat::Commander => "Towers, you command Blue",
                TowersSeat::Pilot => "Towers, you fly Blue2",
                TowersSeat::Spectator => "Towers, you watch the whole game",
            },
            (Target::Sim, true) => match self.plane {
                "t2-cruza" => "Simulator, T2 Cruza with ArduPilot",
                "seeker3" => "Simulator, Seeker 3 with ArduPilot",
                _ => "Simulator, T1-S VTOL with ArduPilot",
            },
            (Target::Sim, false) => match self.hand_flown {
                "air65" => "Simulator, BETAFPV Air65 II",
                "seeker3-betaflight" => "Simulator, Seeker 3 with Betaflight",
                _ => "Simulator, T1-S Ranger",
            },
            (Target::Station, true) => "Ground station with ArduPilot",
            (Target::Station, false) => "Ground station, sticks direct",
        }
    }
}

pub struct Launcher {
    pub choices: Choices,
    maps: Vec<String>,
    devices: Vec<Device>,
    pub mapping: Mapping,
    pub job: Option<Job>,
    /// What LAUNCH was set to when it had to download a map first: it starts when the map is there.
    after_map: Option<Choices>,
    notice: String,
    /// The log pane shows the program's output (`None`) or one of the log files of a run: the
    /// console's debug log, what each ArduPlane printed.
    log_tab: Option<String>,
    /// The log files there are, and the last lines of the one that is shown, read as they grow.
    logs: Vec<LogFile>,
    file_lines: Vec<String>,
    /// The rows of buttons (by id) that MORE has opened out to every line.
    expanded: HashSet<&'static str>,
    /// The log has slid up over the LAUNCH screen.
    pub log_open: bool,
    /// How many times it has slid up: each slide is an animation of its own.
    log_slides: usize,
    /// The program that downloads the real places, once it has been needed.
    fetch: Option<Job>,
    /// The real places that can be flown.
    ready: Vec<String>,
}

/// Whether a real place can be flown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pack {
    Missing,
    Downloading,
    Ready,
}

impl Pack {
    /// What it says under the name of the place.
    fn caption(self) -> Option<&'static str> {
        match self {
            Pack::Missing => Some("NOT DOWNLOADED"),
            Pack::Downloading => Some("DOWNLOADING"),
            Pack::Ready => None,
        }
    }
}

fn pack_state(name: &str) -> PackState {
    visualization_mappack::pack_state(&layout().home.join("maps"), name, &folders::pack_dir(name))
}

/// A picture under Place: its name, as on screen, and its button's id.
pub struct PlaceTile {
    pub name: String,
    pub id: String,
}

/// The pictures under Place for what is picked: the Alpine Valley in summer and in winter, its
/// clubhouse for a plane that flies indoors, and each real place (`maps`), or, for TOWERS, the places
/// the game is played in.
pub fn place_tiles(picked: &Choices, maps: &[String]) -> Vec<PlaceTile> {
    let tile = |name: &str, id: &str| PlaceTile { name: name.into(), id: id.into() };
    if picked.target == Target::Towers {
        return TowersPlace::ALL.iter().map(|p| tile(p.name(), p.id())).collect();
    }
    let mut t = vec![tile("ALPINE VALLEY", "map-none"), tile("ALPINE WINTER", "scene-winter")];
    if picked.flies_indoors() {
        t.push(tile("ALPINE CLUBHOUSE", "scene-clubhouse"));
    }
    t.extend(maps.iter().map(|m| PlaceTile { name: m.to_uppercase(), id: format!("map-{m}") }));
    t
}

/// The picture of a place, by its tile's id: the ones built in, or a real place's own
/// (`maps/NAME/preview.jpg`). Each is read once.
fn picture(id: &str) -> Option<Arc<Image>> {
    use visualization_world::picture::{CLUBHOUSE, TOWERS, VALLEY, WINTER, of_map};
    static PICTURES: Mutex<BTreeMap<String, Option<Arc<Image>>>> = Mutex::new(BTreeMap::new());
    let read = || {
        let jpeg = match id {
            "map-none" | "towers-alpine" => VALLEY.to_vec(),
            "scene-winter" | "towers-winter" => WINTER.to_vec(),
            "scene-clubhouse" => CLUBHOUSE.to_vec(),
            "place-towers" => TOWERS.to_vec(),
            _ => of_map(&layout().home.join("maps").join(id.strip_prefix("map-")?))?,
        };
        Some(Arc::new(Image::from_bytes(ImageFormat::JPEG, jpeg)))
    };
    PICTURES.lock().unwrap().entry(id.to_string()).or_insert_with(read).clone()
}

/// Whether the native ArduPlane is there (the bundle's, or ardupilot/build_native.sh's); without
/// it the station runs ArduPilot in Docker.
fn arduplane_built() -> bool {
    let l = layout();
    match l.program("arduplane") {
        Some(p) => std::path::Path::new(&p).exists(),
        None => ["", "-agent"].iter().any(|s| l.home.join(format!(".ardupilot{s}/build/sitl/bin/arduplane")).exists()),
    }
}

/// Whether the real Betaflight is there for the whoop (the bundle's, or betaflight/build_native.sh's).
fn betaflight_built() -> bool {
    let l = layout();
    l.program("betaflight_SITL").is_some_and(|p| std::path::Path::new(&p).exists())
        || l.home.join(".betaflight/obj/betaflight_SITL").exists()
}

/// Records where an element is painted, by id, for `--expect` (see [`button_bounds`]).
fn recorded(id: SharedString) -> impl IntoElement {
    canvas(move |b, _, _| BUTTONS.with(|m| m.borrow_mut().insert(id, b)), |_, _, _, _| {}).absolute().inset_0()
}

/// One of the three cards along the top: what LAUNCH starts.
fn card(id: &'static str, title: &'static str, sub: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .px_3()
        .py_2()
        .bg(c(if on { ACTIVE_FILL } else { CONTROL }))
        .border_2()
        .border_color(c(if on { GREEN } else { BEZEL_EDGE }))
        .rounded(px(CONTROL_RADIUS))
        .cursor_pointer()
        .hover(|s| s.bg(c(CONTROL_HOVER)))
        .child(div().text_size(px(15.0)).text_color(c(if on { GREEN } else { WHITE })).child(title))
        .child(div().text_size(px(12.0)).text_color(c(GREY)).child(sub))
        .child(recorded(id.into()))
}

/// A picture under Place, with its name, framed green when it is picked.
fn tile(id: &str, name: &str, caption: Option<&'static str>, on: bool) -> Stateful<Div> {
    let id: SharedString = id.to_string().into();
    let pic = match picture(&id) {
        Some(p) => img(p).w(px(176.0)).h(px(99.0)).object_fit(ObjectFit::Cover).into_any_element(),
        None => div().w(px(176.0)).h(px(99.0)).bg(c(SCREEN)).into_any_element(),
    };
    div()
        .id(id.clone())
        .relative()
        .flex()
        .flex_col()
        .w(px(180.0))
        .border_2()
        .border_color(c(if on { GREEN } else { BEZEL_EDGE }))
        .rounded(px(CONTROL_RADIUS))
        .overflow_hidden()
        .cursor_pointer()
        .child(pic)
        .child(
            div()
                .px_2()
                .py_1()
                .text_size(px(12.0))
                .bg(c(if on { ACTIVE_FILL } else { CONTROL }))
                .text_color(c(if on { GREEN } else { WHITE }))
                .flex()
                .justify_between()
                .child(name.to_string())
                .children(caption.map(|t| div().text_size(px(10.0)).text_color(c(AMBER)).child(t))),
        )
        .child(recorded(id))
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Normal,
    Active,
    Caution,
    Danger,
}

fn button(id: impl Into<SharedString>, text: impl Into<SharedString>, style: Style) -> Stateful<Div> {
    let id = id.into();
    let recorded_id = id.clone();
    let (bg, fg, border) = match style {
        Style::Normal => (CONTROL, WHITE, BEZEL_EDGE),
        Style::Active => (ACTIVE_FILL, GREEN, GREEN_DIM),
        Style::Caution => (CAUTION_FILL, AMBER, AMBER),
        Style::Danger => (DANGER_FILL, ON_DANGER, RED),
    };
    div()
        .id(id)
        .relative()
        .px_3()
        .py(px(5.0))
        .bg(c(bg))
        .text_color(c(fg))
        .border_1()
        .border_color(c(border))
        .rounded(px(CONTROL_RADIUS))
        .cursor_pointer()
        .hover(|s| s.bg(c(CONTROL_HOVER)))
        .active(|s| s.opacity(0.7))
        .child(text.into())
        .child(recorded(recorded_id))
}

fn screen(title: &'static str, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(4.0))
        .bg(c(BEZEL))
        .border_1()
        .border_color(c(BEZEL_EDGE))
        .rounded(px(PANEL_RADIUS))
        .p(px(BEZEL_PAD))
        .child(div().px_1().text_size(px(11.0)).text_color(c(GREY)).child(title))
        .child(
            div()
                .id(title)
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                // What does not fit scrolls, text above all.
                .overflow_scroll()
                .gap_2()
                .p_3()
                .bg(c(SCREEN))
                .border_2()
                .border_color(c(0x000000))
                .rounded(px(SCREEN_RADIUS))
                .child(div().flex().flex_col().flex_none().child(body)),
        )
}

fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.0)).text_color(c(GREY)).child(text.into())
}

fn row() -> Div {
    div().flex().flex_wrap().items_center().gap_2()
}

impl Launcher {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // Poll the running program and repaint its log.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this.update(cx, |l, cx| l.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut launcher = Launcher::with_nothing_running();
        launcher.fetch_places();
        launcher
    }

    fn with_nothing_running() -> Self {
        let mut maps: Vec<String> = std::fs::read_dir(layout().home.join("maps"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        maps.sort();
        Launcher {
            choices: Choices { serial: controllers::serial_radios(), ..Choices::default() },
            maps,
            devices: controllers::connected(),
            mapping: controllers::mapping(),
            job: None,
            after_map: None,
            notice: String::new(),
            log_tab: None,
            logs: vec![],
            file_lines: vec![],
            expanded: HashSet::new(),
            log_open: false,
            log_slides: 0,
            fetch: None,
            ready: vec![],
        }
    }

    /// Notes which real places can be flown.
    pub fn look_for_places(&mut self) {
        self.ready = self.maps.iter().filter(|m| pack_state(m) != PackState::Missing).cloned().collect();
    }

    /// Downloads the real places that are missing or out of date, in the background: the launcher
    /// does it when it starts.
    pub fn fetch_places(&mut self) {
        self.look_for_places();
        if self.fetch.as_ref().is_some_and(Job::running)
            || self.maps.iter().all(|m| pack_state(m) == PackState::Current)
        {
            return;
        }
        let (program, args, dir) = self.mapbuild(&self.maps);
        match Job::start("Real places", &program, &args, &dir) {
            Ok(j) => self.fetch = Some(j),
            Err(e) => self.notice = format!("The real places were not downloaded: {e}"),
        }
    }

    /// Ends the download, if one runs.
    pub fn stop_fetch(&mut self) {
        if let Some(mut j) = self.fetch.take() {
            j.kill();
        }
    }

    /// Whether the real place `name` can be flown.
    pub fn pack(&self, name: &str) -> Pack {
        if self.ready.iter().any(|m| m == name) {
            Pack::Ready
        } else if self.fetch.as_ref().is_some_and(Job::running)
            || self.busy() && self.after_map.as_ref().and_then(Choices::map_needed) == Some(name)
        {
            Pack::Downloading
        } else {
            Pack::Missing
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        // The log files of a run, and the end of the one that is shown.
        let logs = debug::list_logs(&layout().data.join("logs"));
        if logs != self.logs {
            self.logs = logs;
        }
        if let Some(name) = &self.log_tab {
            match self.logs.iter().find(|l| &l.name == name) {
                Some(l) => self.file_lines = debug::tail_lines(&l.path, 60),
                None => self.file_lines.clear(),
            }
        }
        // Repaint also for the rows that read last frame's measure (see `fit`).
        cx.notify();
        self.watch_programs();
    }

    /// Notes how far the download and the program are, and what comes after them.
    fn watch_programs(&mut self) {
        if let Some(j) = self.fetch.as_mut().filter(|j| j.running()) {
            j.poll();
            if j.exit.is_some_and(|s| !s.success()) {
                self.notice = "A real place was not downloaded. Pick it and click LAUNCH to try again.".into();
            }
            self.look_for_places();
        }
        if let Some(j) = &mut self.job {
            let was = j.running();
            j.poll();
            if was && !j.running() {
                // The wizard writes controls.cfg; a build may have changed the docs.
                self.mapping = controllers::mapping();
                self.map_ended();
            }
        }
    }

    /// After the download of a map, the program that LAUNCH was clicked for.
    fn map_ended(&mut self) {
        let Some(choices) = self.after_map.take() else { return };
        match &self.job {
            // STOP means the program too.
            Some(j) if j.stopping => {}
            Some(j) if j.exit.is_some_and(|s| s.success()) => {
                // The other places, if they are still to come.
                self.fetch_places();
                self.start(&choices);
            }
            Some(_) => {
                self.notice =
                    "The map is not complete. The parts that came are kept: click LAUNCH to go on from there.".into();
            }
            None => {}
        }
    }

    pub fn shutdown(&mut self) {
        self.after_map = None;
        self.stop_fetch();
        if let Some(j) = &mut self.job {
            j.stop();
            std::thread::sleep(Duration::from_millis(300));
            j.kill();
        }
    }

    /// Back to what the launcher opens on, with nothing running (for `--expect`, between tests).
    pub fn reset(&mut self) {
        self.shutdown();
        self.job = None;
        self.choices = Choices { serial: std::mem::take(&mut self.choices.serial), ..Choices::default() };
        self.mapping = controllers::mapping();
        self.notice.clear();
        self.log_tab = None;
        self.log_open = false;
    }

    /// The pictures under Place, for what is picked now.
    pub fn place_tiles(&self) -> Vec<PlaceTile> {
        place_tiles(&self.choices, &self.maps)
    }

    /// STOP: ends the program, and the log slides down (the line at the bottom says how it ended).
    fn stop(&mut self) {
        if let Some(j) = &mut self.job {
            j.stop();
        }
        self.log_open = false;
    }

    pub fn busy(&self) -> bool {
        self.job.as_ref().is_some_and(Job::running)
    }

    fn run(&mut self, title: &str, program: &str, args: Vec<String>, dir: std::path::PathBuf) {
        if self.busy() {
            return;
        }
        match Job::start(title, program, &args, &dir) {
            Ok(j) => {
                self.notice.clear();
                self.job = Some(j);
            }
            Err(e) => self.notice = e,
        }
        // The log slides up with what the program prints (or why it didn't start).
        self.slide_log_up();
    }

    fn slide_log_up(&mut self) {
        if !self.log_open {
            self.log_open = true;
            self.log_slides += 1;
        }
    }

    /// Starts a program of the project: from the bundle, or built and run by cargo in a checkout.
    fn program(&self, name: &str, crate_dir: &str, flags: Vec<String>) -> (String, Vec<String>, std::path::PathBuf) {
        let l = layout();
        match l.program(name) {
            Some(p) => (p, flags, l.data.clone()),
            None => {
                let mut args: Vec<String> = vec!["run".into(), "--release".into()];
                // The root package's default binary is this launcher.
                if name == "sim001" {
                    args.extend(["--bin".into(), "sim001".into()]);
                }
                args.push("--".into());
                args.extend(flags);
                ("cargo".into(), args, l.home.join(crate_dir))
            }
        }
    }

    /// LAUNCH: the map of the place first, if it is missing, then the program.
    fn launch(&mut self) {
        self.look_for_places();
        let choices = self.choices.clone();
        match choices.map_needed().filter(|m| self.pack(m) != Pack::Ready) {
            Some(name) => {
                // The place that was picked comes first: the background goes on when it is there.
                self.stop_fetch();
                let (program, args, dir) = self.mapbuild(&[name.to_string()]);
                self.run(&format!("Map of {}", name.to_uppercase()), &program, args, dir);
                self.after_map = self.busy().then_some(choices);
            }
            None => self.start(&choices),
        }
    }

    /// `mapbuild` for the real places `names`: what it has downloaded already is used again.
    fn mapbuild(&self, names: &[String]) -> (String, Vec<String>, std::path::PathBuf) {
        let l = layout();
        let (program, mut args, dir) = match l.program("mapbuild") {
            Some(p) => (p, vec![], &l.data),
            None => {
                let args = ["run", "--release", "-p", "visualization_mapbuild", "--"].map(String::from);
                ("cargo".to_string(), args.to_vec(), &l.home)
            }
        };
        args.push("--if-changed".into());
        args.extend_from_slice(names);
        (program, args, dir.clone())
    }

    fn start(&mut self, choices: &Choices) {
        let title = choices.title();
        let (program, args, dir) = match choices.target {
            Target::Sim => self.program("sim001", "", choices.sim_args()),
            Target::Station => {
                self.program("sim001_gcs", "domains/teleoperation/console", choices.station_args(layout().bundled()))
            }
            Target::Towers => self.program("towers_app", "domains/teleoperation/command", choices.towers_args()),
        };
        self.run(title, &program, args, dir);
    }

    fn calibrate(&mut self) {
        let flags = ["--aircraft", "t1s-ranger", "--calibrate"].map(String::from).to_vec();
        let (program, args, dir) = self.program("sim001", "", flags);
        self.run("Controller setup", &program, args, dir);
    }

    /// Writes the manual from the saved test results (`expectation docs`).
    fn render_docs(&mut self) {
        let args = ["run", "-q", "-p", "expectation", "--", "docs", "expectations", "docs"].map(String::from).to_vec();
        self.run("Render the docs", "cargo", args, layout().home.clone());
    }

    fn open(&mut self, path: std::path::PathBuf) {
        if !path.exists() {
            self.notice = format!("{} does not exist yet. Render the docs first.", path.display());
            return;
        }
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        if let Err(e) = std::process::Command::new(opener).arg(&path).spawn() {
            self.notice = format!("{opener}: {e}");
        }
    }

    fn choice<F>(&self, id: &'static str, text: &'static str, on: bool, cx: &mut Context<Self>, f: F) -> Stateful<Div>
    where
        F: Fn(&mut Self) + 'static,
    {
        button(id, text, if on { Style::Active } else { Style::Normal }).on_click(cx.listener(move |this, _, _, cx| {
            f(this);
            cx.notify();
        }))
    }

    /// A row of buttons that shows one line and a MORE button when the rest does not fit; MORE
    /// opens it out (and LESS closes it). Whether it fits is read from the last frame.
    fn fit(&self, id: &'static str, content: Div, cx: &mut Context<Self>) -> Div {
        let open = self.expanded.contains(id);
        let natural = ROWS.with(|r| r.borrow().get(id).copied()).unwrap_or(0.0);
        let measure =
            canvas(move |b, _, _| ROWS.with(|r| r.borrow_mut().insert(id, f32::from(b.size.height))), |_, _, _, _| {})
                .absolute()
                .inset_0();
        let mut clip = div().flex_1().min_w(px(0.0)).overflow_hidden();
        if !open {
            clip = clip.max_h(px(ROW_H));
        }
        div().flex().items_start().gap_2().child(clip.child(content.relative().child(measure))).children(
            (natural > ROW_H + 2.0).then(|| {
                button(format!("more-{id}"), if open { "LESS ▴" } else { "MORE ▾" }, Style::Normal).on_click(
                    cx.listener(move |this, _, _, cx| {
                        if !this.expanded.remove(id) {
                            this.expanded.insert(id);
                        }
                        cx.notify();
                    }),
                )
            }),
        )
    }

    /// The line above LAUNCH: the controllers that are plugged in, what controls.cfg maps, and
    /// whether ArduPlane is built, with the controller's setup.
    fn controller_line(&self, cx: &mut Context<Self>) -> Div {
        let item = |ok: bool, text: String| {
            div()
                .flex()
                .gap_1()
                .text_color(c(if ok { GREEN } else { AMBER }))
                .child(if ok { "✓" } else { "!" })
                .child(text)
        };
        let mut found: Vec<String> = self.devices.iter().map(|d| d.name.clone()).collect();
        found.extend(self.choices.serial.iter().map(|r| {
            if r.radio {
                format!("{} (serial: sticks and telemetry, from the SIM001FC widget)", r.name)
            } else {
                r.name.clone()
            }
        }));
        let controllers = if found.is_empty() {
            item(false, "No radio or gamepad: plug in the TX15 (USB joystick mode) or a controller".into())
        } else {
            item(true, found.join(", "))
        };
        let m = &self.mapping;
        let mapped = if m.exists {
            item(
                true,
                format!(
                    "controls.cfg maps {} channels{}",
                    m.channels.len(),
                    if m.radios.is_empty() { String::new() } else { format!(" for {}", m.radios.join(", ")) }
                ),
            )
        } else {
            item(false, "No controls.cfg: the sim guesses the sticks".into())
        };
        let (built, text) = self.choices.flight_software(arduplane_built(), betaflight_built());
        let software = item(built, text.into());
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .bg(c(BEZEL))
            .rounded(px(CONTROL_RADIUS))
            .child(row().gap_x_4().text_size(px(12.0)).child(controllers).child(mapped).child(software))
            .child(
                row()
                    .child(button("calibrate", "SET UP CONTROLLER", Style::Caution).on_click(cx.listener(
                        |this, _, _, cx| {
                            if this.devices.is_empty() {
                                this.devices = controllers::connected();
                            }
                            this.calibrate();
                            cx.notify();
                        },
                    )))
                    .child(button("rescan", "RESCAN", Style::Normal).on_click(cx.listener(|this, _, _, cx| {
                        this.devices = controllers::connected();
                        this.choices.serial = controllers::serial_radios();
                        this.mapping = controllers::mapping();
                        cx.notify();
                    })))
                    .child(button("cfg", "OPEN CONTROLS.CFG", Style::Normal).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.open(layout().data.join("controls.cfg"));
                            cx.notify();
                        },
                    ))),
            )
    }

    /// The pictures under Place: for TOWERS, the places of the game.
    fn place_pictures(&self, cx: &mut Context<Self>) -> Div {
        let mut tiles = row().items_start();
        let towers = self.choices.target == Target::Towers;
        for t in self.place_tiles() {
            let on = match t.id.as_str() {
                _ if towers => self.choices.towers_place.id() == t.id,
                "map-none" => self.choices.map.is_none() && self.choices.scene_flown() == "valley",
                "scene-winter" => self.choices.map.is_none() && self.choices.scene_flown() == "winter",
                "scene-clubhouse" => self.choices.map.is_none() && self.choices.scene_flown() == "clubhouse",
                id => self.choices.map.as_deref() == id.strip_prefix("map-"),
            };
            let id = t.id.clone();
            let caption = t.id.strip_prefix("map-").filter(|m| *m != "none").and_then(|m| self.pack(m).caption());
            tiles = tiles.child(tile(&t.id, &t.name, caption, on).on_click(cx.listener(move |this, _, _, cx| {
                let c = &mut this.choices;
                if let Some(p) = TowersPlace::ALL.into_iter().find(|p| p.id() == id) {
                    c.towers_place = p;
                    cx.notify();
                    return;
                }
                match id.as_str() {
                    "map-none" => (c.map, c.scene) = (None, "valley"),
                    "scene-winter" => (c.map, c.scene) = (None, "winter"),
                    "scene-clubhouse" => (c.map, c.scene) = (None, "clubhouse"),
                    m => c.map = m.strip_prefix("map-").map(str::to_string),
                }
                cx.notify();
            })));
        }
        let missing = self.choices.map_needed().filter(|m| !self.busy() && self.pack(m) != Pack::Ready).map(|m| {
            note(format!(
                "The map of {} is not on this computer yet (about 70 MB, some minutes). LAUNCH downloads it before the others, then starts.",
                m.to_uppercase()
            ))
        });
        div().flex().flex_col().gap_1().child(note("Place")).child(tiles).children(missing)
    }

    fn launch_panel(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.busy();
        let fc = self.choices.flight_controller;
        let target = self.choices.target;
        let explain = match (target, fc) {
            (Target::Towers, _) => {
                "Two teams of five drones fight for radio towers. In THE VALLEY OF TOWERS there are five, known from the start; in the Alpine Valley, summer or winter, there are nine, and they and both bases are somewhere new each game, found by scouting. You command Blue from the map: click a drone, then a tower, and LOW sends it under the treetops. Starts a game server with ten ArduPlane drones. From source, it needs the AGENT build of ArduPlane; the app has it."
            }
            (Target::Sim, true) => {
                "The T1-S VTOL. The sim starts its own ArduPilot (native build or Docker); fly it with your radio."
            }
            (Target::Sim, false) if self.choices.hand_flown == "air65" => {
                "The BETAFPV Air65 II, a 65 mm tiny whoop, in still air and through its FPV camera. Fly it with your radio as a USB joystick, or on its serial line to get telemetry on the radio. The arm switch and the flight modes are the real one's."
            }
            (Target::Sim, false) if self.choices.hand_flown == "seeker3-betaflight" => {
                "The DeepSpace Seeker 3, a 3 inch freestyle quadcopter on a 4S 850 mAh battery, with Betaflight. A battery lasts about 7 minutes of cruise, or 4 to 5 of freestyle. It has the switches of the Air65 II."
            }
            (Target::Sim, false) => "The plain T1-S Ranger: no flight controller, MANUAL only. Throw it and fly.",
            (Target::Station, true) => {
                "The sim, ArduPilot SITL and the ground control console, tiled over your displays. Uses the native ArduPlane when there is one (ardupilot/build_native.sh, or the bundle), else Docker."
            }
            (Target::Station, false) => {
                "The station with the sticks flying the plane through the sim's own modes. ArduPilot still runs for telemetry, but its outputs are ignored."
            }
        };
        let go = if busy {
            button("stop", "STOP", Style::Danger).on_click(cx.listener(|this, _, _, cx| {
                this.stop();
                cx.notify();
            }))
        } else {
            button("launch", "LAUNCH", Style::Active).on_click(cx.listener(|this, _, _, cx| {
                this.launch();
                cx.notify();
            }))
        };
        let options =
            row().child(go).when(target != Target::Towers, |d| {
                d.child(self.choice("rt", "RAY TRACING", self.choices.raytrace, cx, |t| {
                    t.choices.raytrace = !t.choices.raytrace
                }))
                .children((target == Target::Sim).then(|| {
                    self.choice("fs", "FULL SCREEN", self.choices.fullscreen, cx, |t| {
                        t.choices.fullscreen = !t.choices.fullscreen
                    })
                }))
                .children((self.choices.takes_serial() && self.choices.serial.iter().any(|r| r.radio)).then(|| {
                    self.choice("ser", "TX15 ON SERIAL", self.choices.use_serial, cx, |t| {
                        t.choices.use_serial = !t.choices.use_serial
                    })
                }))
                .children((target == Target::Station).then(|| {
                    self.choice("nb", "SKIP SIM REBUILD", self.choices.no_build, cx, |t| {
                        t.choices.no_build = !t.choices.no_build
                    })
                }))
            });
        let pick = |id: &'static str, title: &'static str, sub: &'static str, t: Target, cx: &mut Context<Self>| {
            card(id, title, sub, target == t).on_click(cx.listener(move |this, _, _, cx| {
                this.choices.target = t;
                cx.notify();
            }))
        };
        screen(
            "LAUNCH",
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(pick("t-sim", "FLY", "The sim on its own", Target::Sim, cx))
                        .child(pick("t-station", "GROUND STATION", "The sim, ArduPilot and the console", Target::Station, cx))
                        .child(pick("t-towers", "TOWERS", "A game of Towers, you command Blue", Target::Towers, cx)),
                )
                .when(target != Target::Towers, |d| {
                    d.child(row()
                        .child(self.choice("fc-on", "WITH ARDUPILOT", fc, cx, |t| t.choices.flight_controller = true))
                        .child(self.choice("fc-off", "WITHOUT ARDUPILOT", !fc, cx, |t| t.choices.flight_controller = false)))
                })
                .when(target != Target::Towers && fc, |d| {
                    d.child(PLANES.iter().fold(row(), |l, &(id, name, button)| {
                        l.child(self.choice(button, name, self.choices.plane == id, cx, move |t| t.choices.plane = id))
                    }))
                })
                .when(target == Target::Sim && !fc, |d| {
                    d.child(HAND_FLOWN.iter().fold(row(), |l, &(id, name, button)| {
                        l.child(self.choice(button, name, self.choices.hand_flown == id, cx, move |t| {
                            t.choices.hand_flown = id
                        }))
                    }))
                })
                .when(target == Target::Towers, |d| {
                    let seat = self.choices.seat;
                    d.child(row()
                        .child(self.choice("seat-commander", "COMMANDER", seat == TowersSeat::Commander, cx, |t| {
                            t.choices.seat = TowersSeat::Commander
                        }))
                        .child(self.choice("seat-pilot", "PILOT", seat == TowersSeat::Pilot, cx, |t| {
                            t.choices.seat = TowersSeat::Pilot
                        }))
                        .child(self.choice("seat-spectator", "SPECTATOR", seat == TowersSeat::Spectator, cx, |t| {
                            t.choices.seat = TowersSeat::Spectator
                        })))
                    .child(note(match seat {
                        TowersSeat::Commander => "COMMANDER: you command Blue from the commander app.",
                        TowersSeat::Pilot => "PILOT: you fly the second Blue drone from its cockpit (keys, a gamepad or the TX15), and the computer commands both teams. Your mission is the order of your commander; fly somewhere else for 5 s and it takes that as your decision. The map of your team is in a corner while the radio reaches you. The game stops when you close the cockpit.",
                        TowersSeat::Spectator => "SPECTATOR: two computer commanders play, and you see the whole game, with no fog.",
                    }))
                })
                .when(target == Target::Towers && self.choices.seat == TowersSeat::Commander, |d| {
                    d.child(row()
                        .child(self.choice("red-computer", "RED: COMPUTER", self.choices.red_computer, cx, |t| {
                            t.choices.red_computer = true
                        }))
                        .child(self.choice("red-nobody", "RED: NOBODY", !self.choices.red_computer, cx, |t| {
                            t.choices.red_computer = false
                        }))
                        .child(self.choice("cams", "DRONE CAMERAS", self.choices.cameras, cx, |t| {
                            t.choices.cameras = !t.choices.cameras
                        })))
                    .child(note("RED: NOBODY is a practice game: Red's drones circle over their base. DRONE CAMERAS starts the 3D view of the game, which sends the camera of each of your drones (the first start takes a while to build it)."))
                })
                .child(note(explain))
                .children(
                    self.choices.serial_radio().map(|r| {
                        let load = if fc && target != Target::Towers { "sticks, telemetry and MAVLink" } else { "sticks and telemetry" };
                        note(format!(
                            "The {} on {} carries the {load}. The model that is chosen on the radio must have the SIM001FC widget on a screen.",
                            r.name, r.path
                        ))
                    }),
                )
                .child(self.place_pictures(cx))
                .child(self.controller_line(cx))
                .child(options),
        )
    }

    /// The log pane: the program's output, or a log file of the run (the console's debug log,
    /// ArduPlane's own output), chosen by the tabs along its top.
    fn log_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut tabs = row().child(
            button("log-output", "OUTPUT", if self.log_tab.is_none() { Style::Active } else { Style::Normal })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.log_tab = None;
                    cx.notify();
                })),
        );
        for l in &self.logs {
            let name = l.name.clone();
            let id: SharedString = format!("log-{}", l.name).into();
            tabs = tabs.child(
                button(
                    id,
                    l.name.to_uppercase(),
                    if self.log_tab.as_deref() == Some(l.name.as_str()) { Style::Active } else { Style::Normal },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.log_tab = Some(name.clone());
                    this.file_lines.clear();
                    cx.notify();
                })),
            );
        }
        let tabs = self.fit("r-tabs", tabs, cx);
        let Some(tab) = &self.log_tab else { return self.output_panel(tabs) };
        let colour = |line: &str| match debug::parse_line(line).map(|e| e.level) {
            Some(Level::Error) => RED,
            Some(Level::Warn) => AMBER,
            Some(Level::Info) => WHITE,
            _ => GREY,
        };
        let mut out = div().flex().flex_col().text_size(px(11.0));
        for l in &self.file_lines {
            out = out.child(div().text_color(c(colour(l))).child(l.clone()));
        }
        let path = self.logs.iter().find(|l| &l.name == tab).map(|l| l.path.display().to_string()).unwrap_or_default();
        screen("DEBUG LOG", div().flex().flex_col().gap_1().child(tabs).child(note(path)).child(out))
    }

    /// How far a download is: a bar, and what it does now.
    fn progress_bar(&self) -> Option<Div> {
        let j = self.job.as_ref()?;
        let (done, what) = j.progress()?;
        let colour = if j.running() { GREEN } else { AMBER };
        let bar = div()
            .h(px(10.0))
            .w_full()
            .bg(c(CONTROL))
            .border_1()
            .border_color(c(BEZEL_EDGE))
            .rounded(px(CONTROL_RADIUS))
            .overflow_hidden()
            .child(div().h_full().w(relative(done)).bg(c(colour)));
        let line = row()
            .text_size(px(12.0))
            .child(div().text_color(c(colour)).child(format!("{:.0} %", done * 100.0)))
            .child(div().text_color(c(WHITE)).child(what));
        Some(div().flex().flex_col().gap_1().py_1().child(bar).child(line))
    }

    fn output_panel(&self, tabs: Div) -> Div {
        let (title, status, color, lines) = match &self.job {
            None => {
                // The download of the real places, if there has been one.
                let lines = self.fetch.as_ref().map(|j| j.log.lock().unwrap().clone()).unwrap_or_default();
                let from = lines.len().saturating_sub(40);
                ("Nothing running".to_string(), String::new(), GREY, lines[from..].to_vec())
            }
            Some(j) => {
                let (s, col) = match j.exit {
                    None if j.stopping => ("stopping".to_string(), AMBER),
                    None => ("running".to_string(), GREEN),
                    Some(st) if st.success() => ("finished".to_string(), GREEN),
                    Some(st) => (format!("ended ({st})"), RED),
                };
                let log = j.log.lock().unwrap();
                let from = log.len().saturating_sub(40);
                (j.title.clone(), s, col, log[from..].to_vec())
            }
        };
        let mut out = div().flex().flex_col().text_size(px(11.0)).text_color(c(GREY));
        for l in lines {
            out = out.child(div().child(l));
        }
        screen(
            "LOG",
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(tabs)
                .child(
                    row()
                        .child(div().text_color(c(WHITE)).child(title))
                        .child(div().text_color(c(color)).child(status)),
                )
                .children(self.progress_bar())
                .children((!self.notice.is_empty()).then(|| div().text_color(c(AMBER)).child(self.notice.clone())))
                .child(out),
        )
    }
}

impl Launcher {
    /// The line along the bottom: LOG ▴ with the state of the program, and the manual's builds.
    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let (state, colour) = match &self.job {
            None => ("Nothing running".to_string(), GREY),
            Some(j) => match j.exit {
                None if j.stopping => (format!("{}: stopping", j.title), AMBER),
                None => match j.progress() {
                    Some((done, _)) => (format!("{}: {:.0} %", j.title, done * 100.0), GREEN),
                    None => (format!("{}: running", j.title), GREEN),
                },
                Some(st) if st.success() => (format!("{}: finished", j.title), GREEN),
                Some(st) => (format!("{}: ended ({st})", j.title), RED),
            },
        };
        row()
            .justify_between()
            .child(
                div()
                    .id("log-open")
                    .relative()
                    .flex()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .cursor_pointer()
                    .rounded(px(CONTROL_RADIUS))
                    .hover(|s| s.bg(c(CONTROL_HOVER)))
                    .child(div().text_color(c(WHITE)).child("LOG ▴"))
                    .child(div().text_color(c(colour)).child(state))
                    .child(recorded("log-open".into()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.slide_log_up();
                        cx.notify();
                    })),
            )
            .child(
                row()
                    .children((!layout().bundled()).then(|| {
                        button("render", "RENDER DOCS", Style::Normal).on_click(cx.listener(|this, _, _, cx| {
                            this.render_docs();
                            cx.notify();
                        }))
                    }))
                    .children((!layout().bundled()).then(|| {
                        button("rerun", "RE-RUN TESTS + RENDER", Style::Normal).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.run(
                                    "Tests and docs",
                                    "cargo",
                                    ["run", "--release", "-p", "sim001_tasks", "--", "docs", "--no-sitl"]
                                        .map(String::from)
                                        .to_vec(),
                                    layout().home.clone(),
                                );
                                cx.notify();
                            },
                        ))
                    })),
            )
    }
}

impl Render for Launcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Only what this frame paints can be clicked (see `button_bounds`).
        BUTTONS.with(|b| b.borrow_mut().clear());
        let launch = self.launch_panel(cx);
        let footer = self.footer(cx);
        let log = self.log_open.then(|| {
            let panel = div()
                .flex()
                .flex_col()
                .size_full()
                .gap_1()
                // STOP is here as well as under the log, which covers it.
                .child(
                    row()
                        .justify_between()
                        .child(row().children(self.busy().then(|| {
                            button("stop", "STOP", Style::Danger).on_click(cx.listener(|this, _, _, cx| {
                                this.stop();
                                cx.notify();
                            }))
                        })))
                        .child(button("log-close", "▾", Style::Normal).on_click(cx.listener(|this, _, _, cx| {
                            this.log_open = false;
                            cx.notify();
                        }))),
                )
                .child(div().flex().flex_col().flex_1().min_h(px(0.0)).child(self.log_panel(cx)));
            div()
                .absolute()
                .left(px(GAP))
                .right(px(GAP))
                .bottom(px(GAP))
                .bg(c(CONSOLE))
                // The log takes the clicks on it: none reaches the screen under it.
                .occlude()
                .child(panel)
                .with_animation(
                    ("log-slide", self.log_slides),
                    Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                    |el, d| el.h(relative(0.62 * d)),
                )
        });
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(GAP))
            .pt(px(34.0))
            .bg(c(CONSOLE))
            .text_color(c(WHITE))
            .text_size(px(13.0))
            .font_family(FONT)
            .child(
                row()
                    .justify_between()
                    .child(div().px_1().text_size(px(18.0)).text_color(c(GREEN)).child("SIM001"))
                    .child(button("open-docs", "OPEN MANUAL", Style::Normal).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.open(layout().home.join("docs/site/index.html"));
                            cx.notify();
                        },
                    ))),
            )
            .child(div().flex().flex_col().flex_1().min_h(px(0.0)).child(launch))
            .child(footer)
            .children(log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx15() -> SerialRadio {
        SerialRadio { name: "TX15".into(), path: "/dev/cu.usbmodem1".into(), radio: true }
    }

    #[test]
    fn the_launcher_opens_on_the_station_with_ardupilot_in_the_alpine_valley() {
        let c = Choices::default();
        assert_eq!((c.target, c.flight_controller, c.map.clone()), (Target::Station, true, None));
        assert_eq!(c.station_args(false), ["--station"]);
        assert_eq!(c.title(), "Ground station with ArduPilot");
    }

    #[test]
    fn the_sim_alone_flies_the_vtol_with_ardupilot_and_the_ranger_without() {
        let mut c = Choices { target: Target::Sim, ..Choices::default() };
        assert_eq!(c.sim_args(), ["--aircraft", "t1s-vtol"]);
        c.flight_controller = false;
        assert_eq!(c.sim_args(), ["--aircraft", "t1s-ranger"]);
        assert_eq!(c.title(), "Simulator, T1-S Ranger");
    }

    /// The line above LAUNCH is about the autopilot that will fly: Betaflight for the whoop.
    #[test]
    fn the_launcher_says_which_autopilot_is_built() {
        let whoop =
            Choices { target: Target::Sim, flight_controller: false, hand_flown: "air65", ..Choices::default() };
        assert_eq!(whoop.flight_software(false, true), (true, "Betaflight built"));
        let (built, why) = whoop.flight_software(true, false);
        assert!(!built && why.contains("betaflight/build_native.sh"));
        let vtol = Choices { flight_controller: true, ..whoop };
        assert_eq!(vtol.flight_software(true, false), (true, "ArduPlane built"));
        assert!(vtol.flight_software(false, true).1.contains("Docker"));
    }

    #[test]
    fn the_whoop_is_flown_in_the_sim_without_ardupilot() {
        let whoop =
            Choices { target: Target::Sim, flight_controller: false, hand_flown: "air65", ..Choices::default() };
        assert_eq!(whoop.sim_args(), ["--aircraft", "air65"]);
        // Every aircraft takes a radio on its serial line.
        let wired = Choices { serial: vec![tx15()], ..whoop.clone() };
        assert_eq!(wired.sim_args(), ["--aircraft", "air65", "--flight-computer", "/dev/cu.usbmodem1"]);
        let ranger = Choices { hand_flown: "t1s-ranger", ..wired };
        assert_eq!(ranger.sim_args(), ["--aircraft", "t1s-ranger", "--flight-computer", "/dev/cu.usbmodem1"]);
        let pilot = Choices { target: Target::Towers, seat: TowersSeat::Pilot, ..ranger.clone() };
        assert_eq!(pilot.towers_args()[..4], ["--fly", "blue:2", "--tx15-serial", "/dev/cu.usbmodem1"]);
        let commander = Choices { seat: TowersSeat::Commander, ..pilot };
        assert!(!commander.towers_args().contains(&"--tx15-serial".to_string()));
        assert_eq!(whoop.title(), "Simulator, BETAFPV Air65 II");
        let seeker = Choices { hand_flown: "seeker3-betaflight", ..whoop.clone() };
        assert_eq!(seeker.sim_args(), ["--aircraft", "seeker3-betaflight"]);
        assert_eq!(seeker.title(), "Simulator, Seeker 3 with Betaflight");
        assert_eq!(seeker.flight_software(false, true), (true, "Betaflight built"));
        let station = Choices { target: Target::Station, ..whoop.clone() };
        assert_eq!(station.station_args(false), ["--station", "--direct"], "the station flies the VTOL");
        let vtol = Choices { flight_controller: true, ..whoop };
        assert_eq!(vtol.sim_args(), ["--aircraft", "t1s-vtol"], "with ArduPilot it is one of its planes");
    }

    #[test]
    fn the_heavy_and_the_light_plane_are_flown_with_ardupilot_in_the_sim_and_the_station() {
        let mut c = Choices { target: Target::Sim, plane: "t2-cruza", ..Choices::default() };
        assert_eq!(c.sim_args(), ["--aircraft", "t2-cruza"]);
        assert_eq!(c.title(), "Simulator, T2 Cruza with ArduPilot");
        assert_eq!(c.station_args(false), ["--station", "--aircraft", "t2-cruza"]);
        c.plane = "seeker3";
        assert_eq!(c.sim_args(), ["--aircraft", "seeker3"]);
        c.flight_controller = false;
        assert_eq!(c.sim_args(), ["--aircraft", "t1s-ranger"], "without ArduPilot it is the Ranger");
    }

    #[test]
    fn the_towers_seat_picks_the_commander_app_the_cockpit_or_the_whole_game() {
        let towers = |seat| Choices { target: Target::Towers, seat, ..Choices::default() };
        assert_eq!(towers(TowersSeat::Commander).towers_args(), ["--serve"]);
        assert_eq!(towers(TowersSeat::Pilot).towers_args(), ["--fly", "blue:2"]);
        // The spectator's app draws the plain map (it has no battlefield): no 3D view to wait for.
        assert_eq!(towers(TowersSeat::Spectator).towers_args(), ["--serve", "--spectate", "--no-cameras"]);
        // RED and DRONE CAMERAS are the commander's: in the other seats the computer commands both
        // teams, and the cockpit draws its own valley.
        let practice = Choices { red_computer: false, cameras: false, ..towers(TowersSeat::Pilot) };
        assert_eq!(practice.towers_args(), ["--fly", "blue:2"]);
        let practice = Choices { red_computer: false, ..towers(TowersSeat::Spectator) };
        assert_eq!(practice.towers_args(), ["--serve", "--spectate", "--no-cameras"]);
        assert!(towers(TowersSeat::Commander).title().starts_with("Towers"));
        assert_eq!(towers(TowersSeat::Pilot).title(), "Towers, you fly Blue2");
        assert_eq!(towers(TowersSeat::Spectator).title(), "Towers, you watch the whole game");
        assert_eq!(Choices::default().seat, TowersSeat::Commander);
    }

    #[test]
    fn towers_shows_its_places_and_the_others_every_place() {
        let maps = vec!["berkeley".to_string(), "cypress".to_string()];
        let at = |target| Choices { target, ..Choices::default() };
        let names = |t| place_tiles(&at(t), &maps).into_iter().map(|p| p.name).collect::<Vec<_>>();
        let every = ["ALPINE VALLEY", "ALPINE WINTER", "BERKELEY", "CYPRESS"];
        assert_eq!(names(Target::Station), every);
        assert_eq!(names(Target::Sim), every);
        assert_eq!(names(Target::Towers), ["THE VALLEY OF TOWERS", "ALPINE VALLEY", "ALPINE WINTER"]);
        let ids: Vec<String> = place_tiles(&at(Target::Sim), &maps).into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["map-none", "scene-winter", "map-berkeley", "map-cypress"]);
        let ids: Vec<String> = place_tiles(&at(Target::Towers), &maps).into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["place-towers", "towers-alpine", "towers-winter"]);
        assert!(ids.iter().all(|id| picture(id).is_some()), "each place of Towers has its picture");
        for t in place_tiles(&at(Target::Sim), &maps) {
            assert!(picture(&t.id).is_some(), "{} has its picture", t.name);
        }
        assert!(picture("map-nowhere").is_none(), "a place without a picture has a plain tile");
    }

    #[test]
    fn the_place_of_towers_goes_to_the_game_in_every_seat() {
        let towers = |seat, towers_place| Choices { target: Target::Towers, seat, towers_place, ..Choices::default() };
        assert_eq!(Choices::default().towers_place, TowersPlace::Valley);
        let winter = TowersPlace::AlpineWinter;
        assert_eq!(towers(TowersSeat::Pilot, winter).towers_args(), ["--fly", "blue:2", "--place", "alpine-winter"]);
        assert_eq!(towers(TowersSeat::Commander, TowersPlace::Alpine).towers_args(), ["--serve", "--place", "alpine"]);
        assert_eq!(
            towers(TowersSeat::Spectator, winter).towers_args(),
            ["--serve", "--spectate", "--no-cameras", "--place", "alpine-winter"]
        );
        assert_eq!(towers(TowersSeat::Pilot, TowersPlace::Valley).towers_args(), ["--fly", "blue:2"]);
    }

    #[test]
    fn winter_goes_to_the_sim_and_the_station_as_a_scene() {
        let c = Choices { scene: "winter", ..Choices::default() };
        assert_eq!(c.sim_args(), ["--aircraft", "t1s-vtol", "--scene", "winter"]);
        assert_eq!(c.station_args(false), ["--station", "--scene", "winter"]);
        let valley = Choices::default();
        assert!(!valley.sim_args().contains(&"--scene".to_string()), "the plain valley needs no scene");
        // A real place has no winter: its map wins.
        let c = Choices { scene: "winter", map: Some("cypress".into()), ..Choices::default() };
        assert_eq!(c.sim_args(), ["--aircraft", "t1s-vtol", "--map", "cypress"]);
    }

    #[test]
    fn the_clubhouse_is_for_the_small_quads() {
        let whoop = Choices {
            target: Target::Sim,
            flight_controller: false,
            hand_flown: "air65",
            scene: "clubhouse",
            ..Choices::default()
        };
        let offered = |c: &Choices| place_tiles(c, &[]).iter().any(|t| t.id == "scene-clubhouse");
        assert!(offered(&whoop) && picture("scene-clubhouse").is_some());
        assert_eq!(whoop.sim_args(), ["--aircraft", "air65", "--scene", "clubhouse"]);
        assert!(offered(&Choices { hand_flown: "seeker3-betaflight", ..whoop.clone() }));
        // A plane, or a quadcopter with ArduPilot, starts in the valley outside.
        for c in [
            Choices { hand_flown: HAND_FLOWN[0].0, ..whoop.clone() },
            Choices { flight_controller: true, ..whoop.clone() },
            Choices { target: Target::Station, ..whoop.clone() },
        ] {
            assert!(!offered(&c));
            assert_eq!(c.place_args(), ["--scene", "winter"]);
        }
    }

    #[test]
    fn towers_needs_no_map_of_a_real_place() {
        let c = Choices { map: Some("cypress".into()), ..Choices::default() };
        assert_eq!(c.map_needed(), Some("cypress"));
        assert_eq!(Choices { target: Target::Sim, ..c.clone() }.map_needed(), Some("cypress"));
        assert_eq!(Choices { target: Target::Towers, ..c }.map_needed(), None);
        assert_eq!(Choices::default().map_needed(), None);
    }

    #[test]
    fn the_place_ray_tracing_and_full_screen_go_to_the_sim() {
        let c = Choices { map: Some("cypress".into()), raytrace: true, fullscreen: true, ..Choices::default() };
        assert_eq!(c.sim_args(), ["--aircraft", "t1s-vtol", "--map", "cypress", "--raytrace", "--fullscreen"]);
        assert_eq!(
            c.station_args(false),
            ["--station", "--map", "cypress", "--raytrace"],
            "the station has no full screen"
        );
    }

    #[test]
    fn without_ardupilot_the_station_flies_the_sticks_direct() {
        let c = Choices { flight_controller: false, ..Choices::default() };
        assert_eq!(c.station_args(false), ["--station", "--direct"]);
        assert_eq!(c.title(), "Ground station, sticks direct");
    }

    #[test]
    fn a_bundle_or_skip_rebuild_does_not_build_the_sim() {
        assert_eq!(Choices::default().station_args(true), ["--station", "--no-build"]);
        assert_eq!(Choices { no_build: true, ..Choices::default() }.station_args(false), ["--station", "--no-build"]);
    }

    #[test]
    fn a_tx15_on_serial_carries_the_line() {
        let mut c = Choices { serial: vec![tx15()], ..Choices::default() };
        assert_eq!(c.station_args(false), ["--station", "--tx15-serial", "/dev/cu.usbmodem1"]);
        c.target = Target::Sim;
        assert_eq!(c.sim_args(), ["--aircraft", "t1s-vtol", "--flight-computer", "/dev/cu.usbmodem1"]);
        c.use_serial = false;
        assert_eq!(c.sim_args(), ["--aircraft", "t1s-vtol"]);
        c.use_serial = true;
        c.flight_controller = false;
        assert_eq!(c.sim_args(), ["--aircraft", "t1s-ranger", "--flight-computer", "/dev/cu.usbmodem1"]);
    }

    #[test]
    fn a_serial_device_that_is_not_a_radio_is_not_used() {
        let other = SerialRadio { name: "Serial device".into(), path: "/dev/cu.usbserial9".into(), radio: false };
        let c = Choices { serial: vec![other], ..Choices::default() };
        assert!(c.serial_radio().is_none());
        assert_eq!(c.station_args(false), ["--station"]);
    }

    /// Runs this test again in a process of its own, with a folder of its own for the real places and a
    /// script in place of each program: `mapbuild` ends when the pack of Berkeley is there, or fails
    /// when there is a file `down`; the others wait. True in that process.
    #[cfg(unix)]
    fn in_a_process_of_its_own(test: &str) -> bool {
        use std::os::unix::fs::PermissionsExt;
        if let Some(exe) = std::env::var_os("LAUNCHER_TEST_STAND_IN") {
            crate::job::use_stand_in(exe.into());
            return true;
        }
        let dir = std::env::temp_dir().join(format!("sim001_{test}_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("maps")).unwrap();
        let exe = dir.join("stand-in");
        let script = r#"#!/bin/sh
case "$*" in *mapbuild*)
  echo "[ 42%] elevation: tile 3 of 6"
  while [ ! -f "$SIM001_MAPS/berkeley/pack.txt" ]; do
    [ -f "$SIM001_MAPS/down" ] && exit 1
    sleep 0.05
  done
  exit 0;;
esac
exec sleep 60
"#;
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([&format!("app::tests::real_time::{test}"), "--exact", "--nocapture"])
            .env("LAUNCHER_TEST_STAND_IN", &exe)
            .env("SIM001_MAPS", dir.join("maps"))
            .env("SIM001_DATA", &dir)
            .output()
            .unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&out.stderr));
        false
    }

    #[cfg(unix)]
    fn write_pack(name: &str) {
        let stamp = visualization_mappack::source_stamp(&layout().home.join("maps"), name).unwrap();
        std::fs::create_dir_all(folders::pack_dir(name)).unwrap();
        std::fs::write(folders::pack_dir(name).join("pack.txt"), format!("source={stamp}\n")).unwrap();
    }

    #[cfg(unix)]
    fn until(l: &mut Launcher, what: &str, done: impl Fn(&Launcher) -> bool) {
        for _ in 0..400 {
            l.watch_programs();
            if done(l) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let job = l.job.as_ref().map(|j| (j.title.clone(), j.running(), j.log.lock().unwrap().clone()));
        l.shutdown();
        panic!("not in 10 s: {what}. The job: {job:?}; the notice: {}", l.notice);
    }

    /// The launcher as it opens the first time, and Berkeley picked to FLY.
    #[cfg(unix)]
    fn first_start() -> Launcher {
        let mut l = Launcher::with_nothing_running();
        assert_eq!(l.pack("berkeley"), Pack::Missing);
        l.fetch_places();
        assert!(l.fetch.as_ref().is_some_and(Job::running) && l.pack("cypress") == Pack::Downloading);
        l.choices = Choices { target: Target::Sim, map: Some("berkeley".into()), ..Choices::default() };
        l
    }

    /// These wait on the clock, on a connection or on a program: CI leaves them out (`--skip real_time::`).
    mod real_time {
        use super::*;

        #[cfg(unix)]
        #[test]
        fn launch_downloads_the_picked_place_before_the_others_and_then_starts() {
            if !in_a_process_of_its_own("launch_downloads_the_picked_place_before_the_others_and_then_starts") {
                return;
            }
            let mut l = first_start();
            l.launch();
            // Berkeley alone, in the log and with its bar; the download of all the places made way.
            assert!(l.fetch.is_none() && l.busy() && l.log_open);
            assert!(l.job.as_ref().unwrap().command().ends_with("-- --if-changed berkeley"));
            assert_eq!((l.pack("berkeley"), l.pack("cypress")), (Pack::Downloading, Pack::Missing));
            until(&mut l, "the progress bar", |l| l.job.as_ref().unwrap().progress().is_some_and(|(p, _)| p == 0.42));
            write_pack("berkeley");
            until(&mut l, "the simulator", |l| l.busy() && l.job.as_ref().unwrap().title.starts_with("Simulator"));
            assert!(l.job.as_ref().unwrap().command().contains("--map berkeley"));
            assert_eq!(l.pack("berkeley"), Pack::Ready);
            assert!(l.fetch.is_some(), "the other places go on in the background");
            // The next time it starts at once.
            l.stop();
            until(&mut l, "the end of the simulator", |l| !l.busy());
            l.launch();
            assert!(l.job.as_ref().unwrap().title.starts_with("Simulator"));
            l.shutdown();
        }

        #[cfg(unix)]
        #[test]
        fn a_download_that_fails_or_is_stopped_starts_nothing() {
            if !in_a_process_of_its_own("a_download_that_fails_or_is_stopped_starts_nothing") {
                return;
            }
            let mut l = first_start();
            l.launch();
            l.stop();
            until(&mut l, "the end of the download", |l| !l.busy());
            assert!(l.job.as_ref().unwrap().title.starts_with("Map of") && l.after_map.is_none());
            std::fs::write(folders::pack_dir("down"), "").unwrap();
            l.launch();
            until(&mut l, "the end of the download that fails", |l| !l.busy());
            assert!(l.job.as_ref().unwrap().title.starts_with("Map of") && l.notice.contains("click LAUNCH"));
            assert_eq!(l.pack("berkeley"), Pack::Missing);
            l.shutdown();
        }
    }
}

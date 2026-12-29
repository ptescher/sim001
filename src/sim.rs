//! Simulation core shared between the render thread and the ArduPilot bridge thread.

use crate::places::{Place, Start};
use crate::{betaflight, betaflight_sitl, clubhouse, places, surface, terrain};
use bevy::math::Vec3;
use recreation_games::pilot::Fbwa;
use recreation_games::{Clock, Field, Kind, PILOTS, Radio, Session, Surroundings};
use recreation_tricks::{Class, Craft, Mode};
use simulation_aircraft::{ActuatorCommands, AircraftParams, t1s_ranger};
use simulation_physics::{self as physics, Environment, FlightState, Obstacle, Obstacles, Phase};
use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlightMode {
    /// Direct stick-to-surface, like the stock PNP plane on a plain receiver.
    Manual,
    /// Self-levelling: sticks command bank and pitch angles.
    Angle,
    /// Betaflight only: self-levelling round the centre of the sticks, rates at their ends.
    Horizon,
    /// Rate mode: sticks command roll/pitch rates, attitude is held when centred.
    Acro,
}

impl FlightMode {
    pub fn next(self) -> Self {
        match self {
            FlightMode::Manual => FlightMode::Angle,
            FlightMode::Angle | FlightMode::Horizon => FlightMode::Acro,
            FlightMode::Acro => FlightMode::Manual,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            FlightMode::Manual => "MANUAL",
            FlightMode::Angle => "ANGLE",
            FlightMode::Horizon => "HORIZON",
            FlightMode::Acro => "ACRO",
        }
    }
}

/// Pilot stick positions, normalized (shared with the Towers cockpit).
pub use visualization_pads::input::Sticks;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindSettings {
    pub speed: f32,
    /// Direction the wind blows FROM, radians clockwise from north.
    pub from_dir: f32,
    pub turbulence: f32,
}

#[derive(Default, Clone, Copy, Debug)]
struct PidState {
    roll_i: f32,
    pitch_i: f32,
    /// The whoop's flight controller's.
    betaflight: betaflight::Memory,
}

pub struct ArduPilotLink {
    pub enabled: bool,
    pub connected: bool,
    pub last_packet: Option<Instant>,
    pub frame_rate: u16,
    pub frame_count: u32,
    pub packets: u64,
    pub pwm: [u16; 16],
    pub mode_index: usize,
    pub arm_switch: bool,
    pub port: u16,
    pub status: String,
    /// Armed state and mode as the ground station sees them over MAVLink (sent on the sensor
    /// feed link), with when they arrived. JSON SITL doesn't tell the sim either.
    pub gcs: Option<(Instant, bool, String)>,
    /// ArduPilot says its pre-arm checks pass (its SYS_STATUS), so that it will arm.
    pub prearm_ok: bool,
    /// What ArduPilot says and reports, for the tests: when one fails, this is what it saw.
    pub watch: ApWatch,
}

/// ArduPilot as the sim's own MAVLink link hears it: its recent messages and last readings.
#[derive(Clone, Debug, Default)]
pub struct ApWatch {
    /// The newest STATUSTEXTs, oldest first.
    pub messages: std::collections::VecDeque<String>,
    /// The estimator's status flags (EKF_STATUS_REPORT), once heard.
    pub ekf_flags: Option<u16>,
    /// The channels ArduPilot received (RC_CHANNELS), in µs.
    pub rc: Option<[u16; 8]>,
    /// The outputs it drives (SERVO_OUTPUT_RAW), in µs.
    pub servo: Option<[u16; 8]>,
    /// Height above home in m, climb in m/s and throttle in % (VFR_HUD).
    pub hud: Option<(f32, f32, u16)>,
}

impl ApWatch {
    /// The estimator can fly on: attitude, horizontal and vertical velocity, and relative and
    /// absolute horizontal position and vertical position are all good. ArduPilot may not send
    /// its estimator status; then there is nothing to wait for.
    pub fn estimator_ready(&self) -> bool {
        const NEEDED: u16 = 1 | 2 | 4 | 8 | 16 | 32;
        self.ekf_flags.is_none_or(|f| f & NEEDED == NEEDED)
    }

    pub fn say(&mut self, text: String) {
        if self.messages.len() >= 30 {
            self.messages.pop_front();
        }
        self.messages.push_back(text);
    }

    /// What ArduPilot was doing, in a few lines, for a test that did not get what it waited for.
    pub fn report(&self, mode: Option<(bool, &str)>) -> String {
        let mut o = String::from("ArduPilot: ");
        match mode {
            Some((armed, m)) => o.push_str(&format!("{m}, {}", if armed { "armed" } else { "disarmed" })),
            None => o.push_str("no heartbeat"),
        }
        match self.ekf_flags {
            Some(f) => o.push_str(&format!(
                "; estimator flags {f:#06x}{}",
                if self.estimator_ready() { " (ready)" } else { " (not ready)" }
            )),
            None => o.push_str("; no estimator status"),
        }
        if let Some(rc) = self.rc {
            o.push_str(&format!("; it receives {rc:?}"));
        }
        if let Some(s) = self.servo {
            o.push_str(&format!("; it drives {s:?}"));
        }
        if let Some((alt, climb, thr)) = self.hud {
            o.push_str(&format!("; {alt:.1} m, climb {climb:+.1} m/s, throttle {thr} %"));
        }
        let last: Vec<&str> = self.messages.iter().rev().take(8).map(String::as_str).collect();
        if !last.is_empty() {
            o.push_str(&format!("; it said: {}", last.into_iter().rev().collect::<Vec<_>>().join(" | ")));
        }
        o
    }
}

impl ArduPilotLink {
    /// Armed and mode from the ground station, if it reported in the last 3 s.
    pub fn vehicle(&self) -> Option<(bool, &str)> {
        self.gcs.as_ref().filter(|g| g.0.elapsed().as_secs_f32() < 3.0).map(|g| (g.1, g.2.as_str()))
    }
}

pub struct SimCore {
    /// What a snapshot holds and a rewind brings back.
    pub domain: DomainState,
    pub params: AircraftParams,
    /// The stand-in radio's last state, from the ground station (`--test-radio`).
    pub test_radio: Option<teleoperation_shared::feed::RadioState>,
    /// The pilot flies with a radio (not the keyboard or a gamepad): its throttle stick is where
    /// the pilot holds it.
    pub pilot_radio: bool,
    /// The radio's arm switch, if the pilot gave it one: up is armed. It decides the arm signal
    /// whatever the keyboard's toggle says.
    pub radio_arm: Option<bool>,
    /// The radio's mode channel in µs, if the pilot gave it one: it goes to ArduPilot as it is.
    pub radio_mode: Option<u16>,
    /// With a flight computer on a UART (`--flight-computer`): the radio channels it gives
    /// ArduPilot, in µs. They replace the sticks, the keyboard and the USB controller.
    pub uart_rc: Option<[u16; 16]>,
    /// A radio is plugged in on its serial line and has not sent any channels yet.
    pub uart_quiet: bool,
    /// What comes on the UART are the pilot's own controls, from the stand-in for a radio (`--radio`).
    pub uart_stand_in: bool,
    /// The whoop flies on the real Betaflight (see `betaflight_sitl`).
    pub whoop_link: Option<betaflight_sitl::Link>,
    pub obstacles: Arc<Obstacles>,
    /// The places in the sky that start a game when the plane flies into them.
    pub places: Vec<Place>,
    /// Diagnostics: the phase last logged, and the clock of the physics trace.
    diag: (Option<Phase>, f32),
    pub ap: ArduPilotLink,
    /// When (sim time) the plane came to lie where it cannot fly from. Not in the domain state: the HUD
    /// asks for it (see `reset_countdown`), not the physics, so a replay does not work it out.
    down_since: Option<f64>,
    /// Each computer pilot's autopilot link, as `ap` is yours.
    pub others: Vec<OtherLink>,
    /// Something that moves the sticks as the plane flies, 60 times a second of sim time (the
    /// acceptance tests' stand-in pilot): it runs inside the physics loop, so it flies the same
    /// whether the sim runs at real time or faster.
    pub hook: Option<Hook>,
    /// FBWA as the autopilots fly it: what the computer pilots' roll and pitch sticks ask for.
    pub fbwa: Fbwa,
}

/// The sim's domain state: what changes as it runs, but not its links to other programs (ArduPilot,
/// Betaflight, the radio) or its test hook. A copy of it is a snapshot (see `crate::replay`), so what a
/// rewind must bring back belongs here.
#[derive(Clone, Debug)]
pub struct DomainState {
    pub state: FlightState,
    pub sticks: Sticks,
    pub mode: FlightMode,
    /// A quadcopter on Betaflight: its arm switch, and whether it is armed.
    pub arm_switch: bool,
    pub armed: bool,
    /// Its turtle mode switch, and whether it armed in turtle mode: the sticks turn it over.
    pub turtle: bool,
    pub flipping: bool,
    pub high_rates: bool,
    pub diff_thrust: bool,
    pub wind: WindSettings,
    pub paused: bool,
    pub last_cmd: ActuatorCommands,
    pub last_wind: Vec3,
    pid: PidState,
    launch_hold: f32,
    /// The plane came back by itself, perhaps with the throttle still open: it does not fly until
    /// the throttle has been closed (and ArduPilot's arm switch has been off).
    pub throttle_first: bool,
    /// Times the aircraft has been reset (sent to the ground station with each video frame).
    pub resets: u16,
    /// With ArduPilot: fly with the sticks through the sim's own modes instead. Physics still
    /// runs in lockstep with SITL, so ArduPilot keeps estimating (and the ground station keeps
    /// its telemetry); its servo outputs are just ignored.
    pub direct: bool,
    /// The game being played (G: a pylon race, T: tag), with its computer pilots.
    pub game: Option<Session>,
    /// The trick lessons, or a game of tricks. It only watches the plane.
    pub tricks: Option<Class>,
    /// The places that start a game are there (I).
    pub places_on: bool,
    /// The place the plane is in: flying in starts its game, being there does not.
    in_place: Option<usize>,
    /// With ArduPilot, the computer pilots' planes, each flown by an autopilot of its own (see
    /// `step_opponent`): they stand on the field beside the pilot box until a game takes them.
    pub parked: Vec<FlightState>,
    hook_clock: f32,
}

/// A function called with the sim and the time since its last call.
pub type Hook = Box<dyn FnMut(&mut SimCore, f32) + Send>;

/// The sim resets a plane that is down for good after this long (s).
pub const RESET_AFTER: f32 = 20.0;

/// How often a hook is called (s of sim time).
const HOOK_DT: f32 = 1.0 / 60.0;

/// A computer pilot's autopilot, as the sim sees it.
#[derive(Clone, Debug, Default)]
pub struct OtherLink {
    pub connected: bool,
    pub last_packet: Option<Instant>,
}

/// FBWA's limits from the plane's ArduPilot parameter files, layered as ArduPilot layers them
/// (a later file wins), over ArduPlane's own defaults.
pub fn fbwa_from_parms(files: &[&str]) -> Fbwa {
    Fbwa::from_parms(files)
}

/// The T1-S's ArduPilot parameters, as ardupilot/start.sh gives them to SITL.
fn t1s_fbwa() -> Fbwa {
    fbwa_from_parms(&[include_str!("../ardupilot/t1s.parm"), include_str!("../ardupilot/t1s-vtol.parm")])
}

/// What it is to the tricks.
fn craft(params: &AircraftParams) -> Craft {
    if !params.surfaces.is_empty() {
        Craft::Plane
    } else if params.whoop {
        Craft::Whoop
    } else {
        Craft::Quad
    }
}

fn expo(x: f32, e: f32) -> f32 {
    e * x * x * x + (1.0 - e) * x
}

/// Where the aircraft starts: a plane beside the pilot, and a quad on Betaflight on the ground nearly 3 m in
/// front, where the pilot sees it without looking at their feet.
fn start(params: &AircraftParams) -> simulation_physics::Start {
    let mut start = terrain::start();
    if params.betaflight.is_some() {
        start.pos += bevy::math::Quat::from_rotation_y(start.heading) * Vec3::NEG_Z * 2.2;
        start.pos.y = surface::height(start.pos.x, start.pos.z);
    }
    start
}

/// A plane higher than this over the ground (m) has taken off.
pub fn takeoff_height(params: &AircraftParams) -> f32 {
    0.3 + match params.start {
        simulation_aircraft::StartStyle::Ground { rest_height } => rest_height,
        simulation_aircraft::StartStyle::Hand => 0.2,
    }
}

impl SimCore {
    /// The sim's domain state now, to come back to with [`restore`](Self::restore).
    pub fn snapshot(&self) -> DomainState {
        self.domain.clone()
    }

    /// Put the sim back as it was at `s`. Its links (ArduPilot, the ground station) and its hook
    /// stay as they are.
    pub fn restore(&mut self, s: &DomainState) {
        self.domain = s.clone();
    }

    /// Do what the pilot did (see [`crate::replay::Input`]).
    pub fn apply(&mut self, input: &crate::replay::Input) {
        use crate::replay::Input;
        match input {
            Input::Sticks(s) => self.domain.sticks = *s,
            Input::Throw => self.launch(),
            Input::Reset => self.reset(),
            Input::AutoReset => self.reset_by_itself(),
            Input::Recharge => self.domain.state.recharge(),
            Input::Game(k) => self.toggle_game(*k),
            Input::Tricks => self.next_tricks(),
            Input::Places(on) => self.domain.places_on = *on,
            Input::Mode(m) => match &mut self.whoop_link {
                Some(link) => link.wanted = Some(*m),
                None => self.domain.mode = *m,
            },
            Input::ArmSwitch(on) => self.set_arm_switch(*on),
            Input::TurtleSwitch(on) => self.set_turtle_switch(*on),
            Input::Rates(high) => self.domain.high_rates = *high,
            Input::DiffThrust(on) => self.domain.diff_thrust = *on,
            Input::Wind(w) => self.domain.wind = *w,
        }
    }

    pub fn new(params: AircraftParams, obstacles: Vec<Obstacle>, ap_enabled: bool, ap_port: u16) -> Self {
        let state = FlightState::new(&params, &start(&params));
        let parked = if ap_enabled {
            (0..PILOTS.len()).map(|i| FlightState::new(&params, &Self::field().hand(i))).collect()
        } else {
            vec![]
        };
        let places = places::lay_out(&Self::field(), craft(&params), &obstacles);
        let domain = DomainState {
            state,
            sticks: Sticks::default(),
            // A quadcopter on Betaflight has no MANUAL: nothing but its flight controller holds it up.
            mode: if params.betaflight.is_some() { FlightMode::Angle } else { FlightMode::Manual },
            arm_switch: false,
            armed: false,
            turtle: false,
            flipping: false,
            high_rates: true,
            diff_thrust: true,
            // The breeze of the field would carry a 25 g whoop away: it starts in still air.
            wind: if params.whoop {
                WindSettings { speed: 0.0, from_dir: 20.0f32.to_radians(), turbulence: 0.0 }
            } else {
                WindSettings { speed: 3.0, from_dir: 20.0f32.to_radians(), turbulence: 0.3 }
            },
            paused: false,
            last_cmd: ActuatorCommands::default(),
            last_wind: Vec3::ZERO,
            pid: PidState::default(),
            launch_hold: 0.0,
            throttle_first: false,
            resets: 0,
            direct: false,
            game: None,
            tricks: None,
            places_on: false,
            in_place: None,
            parked,
            hook_clock: 0.0,
        };
        Self {
            domain,
            obstacles: Arc::new(Obstacles::new(obstacles)),
            diag: (None, 0.0),
            test_radio: None,
            pilot_radio: false,
            radio_arm: None,
            radio_mode: None,
            uart_rc: None,
            uart_quiet: false,
            uart_stand_in: false,
            whoop_link: None,
            ap: ArduPilotLink {
                enabled: ap_enabled,
                connected: false,
                last_packet: None,
                frame_rate: 0,
                frame_count: 0,
                packets: 0,
                pwm: [0; 16],
                // The mode switch starts in its first position (for the VTOL, QHOVER).
                mode_index: 0,
                arm_switch: false,
                port: ap_port,
                status: String::from("waiting for SITL"),
                gcs: None,
                prearm_ok: false,
                watch: ApWatch::default(),
            },
            down_since: None,
            places,
            others: if ap_enabled { vec![OtherLink::default(); PILOTS.len()] } else { vec![] },
            hook: None,
            fbwa: t1s_fbwa(),
            params,
        }
    }

    /// Where the games are played: the pilot box, facing down the field.
    pub fn field() -> Field {
        let p = terrain::pilot_pos();
        Field { pilot: Vec3::new(p.x, terrain::ground_height(p.x, p.z), p.z), heading: terrain::launch_heading() }
    }

    /// G or T: start that game, with the plane back in the hand on a fresh pack, or stop it if
    /// it is the one being played.
    pub fn toggle_game(&mut self, kind: Kind) {
        let same = self.domain.game.as_ref().is_some_and(|g| g.kind == kind);
        self.put_the_game_away();
        if same {
            return;
        }
        if self.ap.enabled {
            // Nobody's autopilot restarts (it takes a minute): your plane is carried to the
            // pilot box, the computer pilots' to their places, and the countdown waits for them.
            self.domain.state.reset_to_hand(&self.params, &start(&self.params));
            self.domain.state.recharge();
            let planes = std::mem::take(&mut self.domain.parked);
            let session = match kind {
                Kind::Race => Session::race(Self::field()),
                Kind::Tag => Session::tag(Self::field()),
            };
            self.domain.game = Some(session.with_autopilots(self.params.clone(), self.fbwa, planes));
            return;
        }
        self.reset();
        self.domain.state.snap_to_hand();
        self.domain.state.recharge();
        self.domain.game = Some(match kind {
            Kind::Race => Session::race(Self::field()).after_takeoff(),
            Kind::Tag => Session::tag(Self::field()).after_takeoff(),
        });
    }

    fn put_the_game_away(&mut self) {
        self.domain.tricks = None;
        if let Some(game) = self.domain.game.take()
            && self.ap.enabled
        {
            // The computer pilots' planes stay where they are, with their autopilots.
            self.domain.parked = game.into_planes();
        }
    }

    /// K: the trick lessons, then each game of tricks, then none.
    pub fn next_tricks(&mut self) {
        let next = match &self.domain.tricks {
            None => Some(Mode::ALL[0]),
            Some(c) => Mode::ALL.iter().position(|m| *m == c.mode).and_then(|i| Mode::ALL.get(i + 1)).copied(),
        };
        self.put_the_game_away();
        if let Some(mode) = next {
            self.start_tricks(mode);
        }
    }

    fn start_tricks(&mut self, mode: Mode) {
        self.put_the_game_away();
        let seed = (self.domain.state.time * 1000.0) as u32;
        self.domain.tricks = Some(Class::new(mode, craft(&self.params), seed));
    }

    /// Tag for a plane that is flying: it flies on, on the battery it has.
    fn start_tag_in_the_air(&mut self) {
        self.put_the_game_away();
        let mut session = Session::tag(Self::field());
        if self.ap.enabled {
            let planes = std::mem::take(&mut self.domain.parked);
            session = session.with_autopilots(self.params.clone(), self.fbwa, planes);
        }
        self.domain.game = Some(session.in_the_air());
    }

    /// The trees and buildings of the world, once they are loaded: the places keep clear of them.
    pub fn set_obstacles(&mut self, obstacles: Arc<Obstacles>) {
        self.places = places::lay_out(&Self::field(), craft(&self.params), obstacles.all());
        self.obstacles = obstacles;
    }

    /// The places are there now: not while a game or a lesson is on.
    pub fn places_open(&self) -> bool {
        let playing = self.domain.game.as_ref().is_some_and(|g| !matches!(g.clock, Clock::Stopped { .. }));
        let learning = self.domain.tricks.as_ref().is_some_and(|c| !c.over);
        self.domain.places_on && !playing && !learning
    }

    /// After each step of the physics: the judge of the tricks looks at the plane, and a plane that
    /// has flown into a place starts its game. Neither touches the plane.
    fn watch_the_plane(&mut self, dt: f32) {
        let s = &self.domain.state;
        let flying = matches!(s.phase, Phase::Launching | Phase::Flying) && s.carry.is_none() && !s.on_ground;
        if let Some(class) = &mut self.domain.tricks {
            let agl = s.pos.y - surface::height(s.pos.x, s.pos.z);
            class.watch(&recreation_tricks::Plane { pos: s.pos, rot: s.rot, agl, flying }, dt);
        }
        let now = self.places.iter().position(|p| flying && p.holds(s.pos));
        let before = std::mem::replace(&mut self.domain.in_place, now);
        if let Some(i) = now
            && now != before
            && self.places_open()
        {
            match self.places[i].start {
                Start::Tag => self.start_tag_in_the_air(),
                Start::Tricks(mode) => self.start_tricks(mode),
            }
        }
    }

    /// A throw is allowed now: not during a game's countdown.
    pub fn may_launch(&self) -> bool {
        self.domain.game.as_ref().is_none_or(|g| g.may_launch())
    }

    /// Move the arm switch of a quadcopter on Betaflight.
    /// Like Betaflight, it arms only as the
    /// switch goes on, with the throttle closed.
    pub fn set_arm_switch(&mut self, on: bool) {
        let was = self.domain.arm_switch;
        self.domain.arm_switch = on;
        match &mut self.whoop_link {
            // The real Betaflight decides, and says so.
            Some(link) => link.blocked &= on,
            None => {
                let already = self.domain.armed;
                self.domain.armed = on && (already || (!was && self.domain.sticks.throttle < betaflight::CLOSED));
                // The turtle switch counts as it arms, and not later.
                self.domain.flipping =
                    self.domain.armed && if already { self.domain.flipping } else { self.domain.turtle };
            }
        }
    }

    /// Move the turtle mode switch of a quadcopter on Betaflight. Like Betaflight, it disarms when the
    /// switch goes off in turtle mode: the motors must not start the other way round by surprise.
    pub fn set_turtle_switch(&mut self, on: bool) {
        self.domain.turtle = on;
        // (The real Betaflight does so itself.)
        if self.whoop_link.is_none() && !on && self.domain.flipping {
            (self.domain.armed, self.domain.flipping) = (false, false);
        }
    }

    /// The plane is thrown to fly. A quadcopter on Betaflight lifts itself off the ground.
    fn is_thrown(&self) -> bool {
        self.params.betaflight.is_none()
    }

    /// Space: throw the plane, if a throw is allowed: from the hand, or picked up off the ground.
    pub fn launch(&mut self) {
        if self.may_launch() && self.is_thrown() {
            self.domain.state.throw(&self.params);
        }
    }

    pub fn reset(&mut self) {
        self.domain.state.reset_to_hand(&self.params, &start(&self.params));
        // With a ground station attached it restarts ArduPilot on a reset (see the feed), so
        // snap straight back to the hand. Otherwise the plane is carried back, which keeps
        // ArduPilot's estimators consistent without a restart.
        if self.ap.enabled && self.ap.vehicle().is_some() {
            self.domain.state.snap_to_hand();
        }
        self.domain.resets = self.domain.resets.wrapping_add(1);
        self.domain.pid = PidState::default();
        self.domain.launch_hold = 0.0;
        self.domain.throttle_first = false;
        // Nobody picks up an armed whoop. The switch stays where the pilot has it.
        (self.domain.armed, self.domain.flipping) = (false, false);
        // The battery of a small quadcopter lasts minutes: each flight starts on a fresh one.
        if self.params.betaflight.is_some() {
            self.domain.state.recharge();
        }
        if let Some(link) = &mut self.whoop_link {
            // A radio's switch counts again once it has been off; the B key's goes off by itself.
            let radio = link.aux.is_some() || self.uart_rc.is_some();
            self.domain.arm_switch &= radio;
            link.blocked = self.domain.arm_switch;
            // Betaflight feels every move: it is not carried through the air.
            self.domain.state.snap_to_hand();
        }
    }

    /// The plane lies on its back. A quadcopter on Betaflight does not arm on its side either.
    pub fn turned_over(&self) -> bool {
        let s = &self.domain.state;
        let most = if self.params.betaflight.is_some() { 0.5 } else { -0.3 };
        s.phase == Phase::Flying && s.on_ground && (s.rot * Vec3::Y).y < most && s.vel.length() < 0.5
    }

    /// Its pilot can turn it over: turtle mode is Betaflight's, and it takes a battery.
    fn can_turn_over(&self) -> bool {
        self.params.betaflight.is_some() && self.domain.state.used_mah < self.params.battery_capacity_mah
    }

    /// The plane lies where it cannot fly from: crashed, or on its back for good.
    fn is_down(&self) -> bool {
        self.domain.state.phase == Phase::Crashed || self.turned_over() && !self.can_turn_over()
    }

    /// While the plane is down for good: the time (s) until the sim resets it.
    pub fn reset_countdown(&mut self) -> Option<f32> {
        if !self.is_down() {
            self.down_since = None;
            return None;
        }
        let now = self.domain.state.time;
        // (A rewind takes the clock back.)
        let since = self.down_since.map_or(now, |t| t.min(now));
        self.down_since = Some(since);
        Some((RESET_AFTER - (now - since) as f32).max(0.0))
    }

    /// The reset at the end of the countdown. The pilot may have left the throttle open: the plane
    /// must not go again by itself.
    fn reset_by_itself(&mut self) {
        self.reset();
        self.domain.throttle_first = true;
        // (The key's switch goes off by itself, a radio's stays where it is.)
        self.ap.arm_switch = false;
    }

    /// Wind at a point: mean wind with a boundary-layer profile plus turbulence.
    pub fn wind_at(&self, pos: Vec3, t: f64) -> Vec3 {
        wind_at(&self.domain.wind, pos, t)
    }

    /// Compute actuator commands from the sticks via the onboard (non-ArduPilot) flight modes.
    fn stick_commands(&mut self, dt: f32) -> ActuatorCommands {
        let s = self.domain.sticks;
        let st = &self.domain.state;
        let rate = if self.domain.high_rates { 1.0 } else { 0.65 };
        if let Some(bf) = &self.params.betaflight {
            if !self.domain.armed {
                self.domain.pid.betaflight = Default::default();
                return ActuatorCommands::default();
            }
            if self.domain.flipping {
                self.domain.pid.betaflight = Default::default();
                return betaflight::turn_over(&self.params, st, &s);
            }
            return betaflight::fly(
                self.domain.mode,
                bf,
                &self.params,
                st,
                &s,
                rate,
                &mut self.domain.pid.betaflight,
                dt,
            );
        }
        let (roll, pitch, _) = physics::euler(st.rot);
        let (p, q, _r) = physics::body_rates(st.omega);
        let v = st.airspeed.max(6.0);
        // Gain scheduling: surface effectiveness grows with dynamic pressure.
        let gs = (13.0 / v).powi(2).clamp(0.25, 2.5);

        let (ail, ele) = match self.domain.mode {
            FlightMode::Manual => (expo(s.roll, 0.3) * rate, expo(s.pitch, 0.3) * rate),
            FlightMode::Angle | FlightMode::Horizon => {
                let tr = s.roll * 55f32.to_radians();
                // Climb bias at high throttle, so a hands-off launch climbs away.
                let tp = s.pitch * 35f32.to_radians() + (3.0 + 16.0 * (s.throttle - 0.5).max(0.0)).to_radians();
                let er = tr - roll;
                let ep = tp - pitch;
                self.domain.pid.pitch_i = (self.domain.pid.pitch_i + ep * dt * 0.8).clamp(-0.3, 0.3);
                let ail = (1.6 * er - 0.18 * p) * gs;
                // Extra elevator in a bank to hold altitude.
                let coord = 0.25 * (1.0 / roll.cos().abs().max(0.4) - 1.0);
                let ele = (1.8 * ep - 0.15 * q + self.domain.pid.pitch_i) * gs + coord;
                (ail, ele)
            }
            FlightMode::Acro => {
                let tp_rate = expo(s.roll, 0.4) * 5.5 * rate;
                let tq_rate = expo(s.pitch, 0.4) * 3.0 * rate;
                self.domain.pid.roll_i = (self.domain.pid.roll_i + (tp_rate - p) * dt).clamp(-1.0, 1.0);
                self.domain.pid.pitch_i = (self.domain.pid.pitch_i + (tq_rate - q) * dt).clamp(-1.0, 1.0);
                let ail = (0.09 * tp_rate + 0.12 * (tp_rate - p) + 0.25 * self.domain.pid.roll_i) * gs;
                let ele = (0.12 * tq_rate + 0.20 * (tq_rate - q) + 0.35 * self.domain.pid.pitch_i) * gs;
                (ail, ele)
            }
        };
        let rud = expo(s.yaw, 0.2) * rate;
        let thr = s.throttle.clamp(0.0, 1.0);
        let dt_mix = if self.domain.diff_thrust && thr > 0.05 { 0.1 * rud } else { 0.0 };
        let thr_l = (thr + dt_mix).clamp(0.0, 1.0);
        let thr_r = (thr - dt_mix).clamp(0.0, 1.0);
        // V-tail rudder mix at 50%, as typically set up on the real plane.
        let mut cmd = t1s_ranger::mix(ail.clamp(-1.0, 1.0), ele.clamp(-1.0, 1.0), 0.5 * rud, [thr_l, thr_r]);
        // A VTOL flown from the sticks is a plane: the wing motors point forward.
        for m in &self.params.motors {
            if let Some(t) = m.tilt {
                cmd.out[t.channel] = 1.0;
            }
        }
        cmd
    }

    /// Hand-launch automatically once throttle is held up, like a real throw.
    fn auto_launch(&mut self, throttle: f32, dt: f32) {
        if self.domain.state.phase == Phase::Held
            && self.may_launch()
            && self.is_thrown()
            && !self.domain.throttle_first
        {
            if throttle > 0.55 {
                self.domain.launch_hold += dt;
                if self.domain.launch_hold > 0.6 {
                    self.domain.state.launch();
                    self.domain.launch_hold = 0.0;
                }
            } else {
                self.domain.launch_hold = 0.0;
            }
        }
    }

    pub fn launch_progress(&self) -> f32 {
        (self.domain.launch_hold / 0.6).clamp(0.0, 1.0)
    }

    /// Standalone step (built-in flight modes).
    pub fn step_standalone(&mut self, dt: f32) {
        self.run_hook(dt);
        let cmd = self.stick_commands(dt);
        self.auto_launch(self.domain.sticks.throttle, dt);
        self.step_physics(&cmd, dt);
    }

    fn run_hook(&mut self, dt: f32) {
        self.domain.hook_clock += dt;
        if self.domain.hook_clock < HOOK_DT || self.hook.is_none() {
            return;
        }
        let since = std::mem::take(&mut self.domain.hook_clock);
        if let Some(mut hook) = self.hook.take() {
            hook(self, since);
            self.hook = Some(hook);
        }
    }

    /// A step on the real Betaflight's motor outputs (0..1, in its own order).
    pub fn step_whoop(&mut self, motors: &[f32; 4], dt: f32) {
        self.run_hook(dt);
        let mut cmd = ActuatorCommands::default();
        cmd.out[..4].copy_from_slice(motors);
        self.step_physics(&cmd, dt);
    }

    /// Lockstep step driven by ArduPilot servo outputs.
    pub fn step_ardupilot(&mut self, pwm: &[u16; 16], dt: f32) {
        if self.domain.direct {
            self.step_standalone(dt);
            return;
        }
        // The tests' stand-in pilot holds the sticks through the hook, as it does without ArduPilot.
        self.run_hook(dt);
        // What each output does is in the plane's description (for the T1-S, SERVO1 to SERVO5
        // are the aileron, the V-tail panels and the throttles: see ardupilot/t1s.parm).
        let cmd = ActuatorCommands::from_pwm(&self.params, pwm);
        self.auto_launch(cmd.forward_throttle(&self.params), dt);
        self.step_physics(&cmd, dt);
        self.trace_physics(Some(pwm), dt);
    }

    /// Diagnostics: logs each change of the flight phase, and with SIM001_TRACE_PHYSICS=1 the
    /// physics once a second (what holds the plane, and what the motors do).
    fn trace_physics(&mut self, pwm: Option<&[u16; 16]>, dt: f32) {
        let s = &self.domain.state;
        if self.diag.0 != Some(s.phase) {
            eprintln!(
                "physics: phase {:?} -> {:?} at t={:.1} (carry {}, height {:.2} m)",
                self.diag.0,
                s.phase,
                s.time,
                s.carry.is_some(),
                s.pos.y
            );
            self.diag.0 = Some(s.phase);
        }
        static TRACE: std::sync::LazyLock<bool> =
            std::sync::LazyLock::new(|| std::env::var("SIM001_TRACE_PHYSICS").is_ok_and(|v| v == "1"));
        self.diag.1 += dt;
        if *TRACE && self.diag.1 >= 1.0 {
            self.diag.1 = 0.0;
            let thrust: Vec<String> = s.thrust.iter().map(|t| format!("{t:.1}")).collect();
            let tilt: Vec<String> = s.tilt.iter().map(|t| format!("{:.0}", t.to_degrees())).collect();
            eprintln!(
                "physics: t={:.1} phase {:?} carry {} ground {} pos ({:.1},{:.2},{:.1}) vy {:.2} battery {:.2} V {:.1} A {:.0} mAh used thrust [{}] N tilt [{}] deg cmd {:?} pwm {:?}",
                s.time,
                s.phase,
                s.carry.is_some(),
                s.on_ground,
                s.pos.x,
                s.pos.y,
                s.pos.z,
                s.vel.y,
                s.voltage,
                s.current,
                s.used_mah,
                thrust.join(" "),
                tilt.join(" "),
                self.domain.last_cmd.out,
                pwm.map(|p| &p[..8])
            );
        }
    }

    fn step_physics(&mut self, cmd: &ActuatorCommands, dt: f32) {
        let ardupilot_may_arm = self.ap.enabled && !self.domain.direct && self.arm_switch_is_on();
        self.domain.throttle_first &= self.domain.sticks.throttle >= betaflight::CLOSED || ardupilot_may_arm;
        let wind = self.wind_at(self.domain.state.pos, self.domain.state.time);
        self.domain.last_wind = wind;
        let env = Environment { wind };
        physics::step(&self.params, &mut self.domain.state, cmd, &env, &terrain::WorldTerrain, &self.obstacles, dt);
        self.domain.last_cmd = *cmd;
        // The computer pilots fly in the same wind, over the same ground and trees.
        if let Some(game) = &mut self.domain.game {
            let w = self.domain.wind;
            let world = Surroundings {
                ground: &terrain::WorldTerrain,
                obstacles: &self.obstacles,
                wind: &move |p, t| wind_at(&w, p, t),
            };
            game.step(&self.domain.state, &world, dt);
        }
        self.watch_the_plane(dt);
    }

    /// The name of the radio's mode switch position `i`, for the HUD.
    pub fn rc_mode_name(&self, i: usize) -> &'static str {
        self.params.rc_modes.get(i).copied().unwrap_or("-")
    }

    /// The mode the radio's mode channel is on, as ArduPilot reads it.
    pub fn mode_switch_name(&self) -> &'static str {
        self.rc_mode_name(simulation_aircraft::rc_mode_slot(self.rc_channels()[7]))
    }

    /// The arm signal being sent: the radio's switch if it has one, else the keyboard's toggle.
    pub fn arm_switch_is_on(&self) -> bool {
        self.radio_arm.unwrap_or(self.ap.arm_switch)
    }

    /// The throttle channel for a stick position. A VTOL in a Q mode (or GUIDED, which hovers)
    /// reads the stick as a climb rate with the middle holding height. A radio's stick goes as it
    /// is. The keyboard and gamepads idle with the throttle closed, so for them a closed throttle
    /// is sent as the middle and full throttle as a full climb. Everywhere else the stick is a
    /// plain throttle, and so it is if the mode isn't known (no console) or the plane is still
    /// disarmed: ArduPilot arms only with the throttle stick at the bottom.
    fn throttle_pwm(&self, throttle: f32) -> u16 {
        let t = throttle.clamp(0.0, 1.0);
        let q_mode = self.ap.vehicle().is_some_and(|(armed, m)| armed && (m.starts_with('Q') || m == "GUIDED"));
        if q_mode && !self.pilot_radio && self.params.motors.iter().any(|m| m.lift) {
            (1500.0 + 500.0 * t).round() as u16
        } else {
            (1000.0 + 1000.0 * t).round() as u16
        }
    }

    /// RC channel PWMs sent to ArduPilot (AETR + aux, ch8 = flight mode). With a flight computer
    /// on a UART, they are what it reads from the TX15.
    pub fn rc_channels(&self) -> [u16; 8] {
        let mut rc = match self.uart_rc {
            Some(rc) => std::array::from_fn(|i| rc[i]),
            None => self.pilot_channels(),
        };
        // In a game with ArduPilot nobody arms before GO, whatever is carrying the radio.
        // And after a crash, not until the switch has been off.
        if self.ap.enabled && (!self.may_launch() || self.domain.throttle_first) {
            rc[4] = rc[4].min(1100);
        }
        rc
    }

    /// The channels the pilot's own controls make: what a TX15 stand-in puts on the UART.
    pub fn pilot_channels(&self) -> [u16; 8] {
        let s = self.domain.sticks;
        let c = |x: f32| (1500.0 + 500.0 * x.clamp(-1.0, 1.0)).round() as u16;
        [
            c(s.roll),
            // ArduPlane: RC2 above trim = nose up.
            c(s.pitch),
            self.throttle_pwm(s.throttle),
            c(s.yaw),
            // RC5_OPTION = 153 (arm/disarm switch), on channel 5 as ExpressLRS needs. In a game
            // with ArduPilot nobody arms before GO, so the switch is held off until then.
            if self.radio_arm.unwrap_or(self.ap.arm_switch) && (!self.ap.enabled || self.may_launch()) {
                1900
            } else {
                1100
            },
            1500,
            1500,
            self.radio_mode.unwrap_or_else(|| simulation_aircraft::rc_mode_pwm(self.ap.mode_index)),
        ]
    }

    /// One step of computer pilot `i`'s plane, in lockstep with its own autopilot (`pwm` is what
    /// that autopilot sends), and the sensor packet for it, with what the computer pilot's radio
    /// sends after the step.
    pub fn step_opponent(&mut self, i: usize, pwm: &[u16; 16], dt: f32) -> String {
        if let Some(link) = self.others.get_mut(i) {
            link.connected = true;
            link.last_packet = Some(Instant::now());
        }
        let cmd = ActuatorCommands::from_pwm(&self.params, pwm);
        let w = self.domain.wind;
        let ground = &terrain::WorldTerrain;
        let (state, radio) = match &mut self.domain.game {
            Some(game) if i < game.opponents.len() => {
                let s = &mut game.opponents[i].state;
                let wind = wind_at(&w, s.pos, s.time);
                physics::step(&self.params, s, &cmd, &Environment { wind }, ground, &self.obstacles, dt);
                let radio = game.radio(i, ground, dt);
                (&game.opponents[i].state, radio)
            }
            _ => {
                let Some(s) = self.domain.parked.get_mut(i) else { return String::new() };
                let wind = wind_at(&w, s.pos, s.time);
                physics::step(&self.params, s, &cmd, &Environment { wind }, ground, &self.obstacles, dt);
                // Parked: switch off, throttle down, in the mode switch's first position.
                (&self.domain.parked[i], Radio::default())
            }
        };
        let wind = wind_at(&w, state.pos, state.time);
        sitl_json(state, wind, &radio_channels(&radio))
    }

    /// Build the JSON sensor packet for ArduPilot's JSON SITL backend.
    pub fn sitl_json(&self) -> String {
        sitl_json(&self.domain.state, self.domain.last_wind, &self.rc_channels())
    }
}

/// The RC channels a computer pilot's radio sends (AETR, the arm switch on 5, the mode on 8).
fn radio_channels(r: &Radio) -> [u16; 8] {
    let c = |x: f32| (1500.0 + 500.0 * x.clamp(-1.0, 1.0)).round() as u16;
    let s = r.sticks;
    [
        c(s.aileron),
        c(s.elevator),
        (1000.0 + 1000.0 * s.throttle.clamp(0.0, 1.0)).round() as u16,
        c(s.rudder),
        if r.arm { 1900 } else { 1100 },
        1500,
        1500,
        simulation_aircraft::rc_mode_pwm(r.mode),
    ]
}

/// The JSON sensor packet for ArduPilot's JSON SITL backend: a plane's state, the wind it flies
/// in, and the RC channels its radio sends.
fn sitl_json(s: &FlightState, wind: Vec3, rc: &[u16; 8]) -> String {
    let p = terrain::pilot_pos();
    simulation_sitl::sensor_json(s, wind, rc, Vec3::new(p.x, terrain::ground_height(p.x, p.z), p.z))
}

/// Wind at a point: mean wind with a boundary-layer profile plus turbulence. There is none indoors.
pub fn wind_at(w: &WindSettings, pos: Vec3, t: f64) -> Vec3 {
    if clubhouse::indoors(pos) {
        return Vec3::ZERO;
    }
    let to_dir = -Vec3::new(w.from_dir.sin(), 0.0, -w.from_dir.cos());
    let agl = (pos.y - terrain::ground_height(pos.x, pos.z)).max(0.3);
    let profile = (agl / 10.0).powf(0.16).min(1.4);
    let mean = to_dir * w.speed * profile;
    let t = t as f32;
    let amp = w.turbulence * (0.6 + 0.25 * w.speed);
    let s = pos * 0.02;
    let turb = Vec3::new(
        (t * 0.71 + s.x * 1.3).sin() * 0.6 + (t * 1.93 + s.z * 2.1 + 1.0).sin() * 0.4,
        ((t * 1.17 + s.z * 1.7 + 2.0).sin() * 0.6 + (t * 2.71 + s.x * 2.3).sin() * 0.4) * 0.5,
        (t * 0.83 + s.z * 1.1 + 4.0).sin() * 0.6 + (t * 2.29 + s.x * 1.9 + 3.0).sin() * 0.4,
    ) * amp;
    mean + turb
}

pub fn wrap_deg(rad: f32) -> f32 {
    let d = rad * 180.0 / PI;
    (d % 360.0 + 360.0) % 360.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vtol() -> SimCore {
        SimCore::new((simulation_aircraft::find("t1s-vtol").unwrap().params)(), vec![], true, 9002)
    }

    fn in_mode(c: &mut SimCore, mode: &str) {
        c.ap.gcs = Some((Instant::now(), true, mode.into()));
    }

    /// The sim starts in the pilot's view: a whoop at the pilot's feet would be looked down on.
    #[test]
    fn the_whoop_starts_in_front_of_the_pilot() {
        let whoop = SimCore::new((simulation_aircraft::find("air65").unwrap().params)(), vec![], false, 0);
        let p = terrain::pilot_pos();
        let to = Vec3::new(whoop.domain.state.pos.x - p.x, 0.0, whoop.domain.state.pos.z - p.z);
        let ahead = bevy::math::Quat::from_rotation_y(terrain::launch_heading()) * Vec3::NEG_Z;
        assert!((2.5..4.0).contains(&to.length()), "{} m away", to.length());
        assert!(to.normalize().dot(ahead) > 0.95, "straight ahead: {to}");
        let (at, home) = (vtol().domain.state.pos, terrain::start().pos);
        assert_eq!((at.x, at.z), (home.x, home.z), "ArduPilot's home stays");
    }

    /// The clubhouse keeps the wind out.
    #[test]
    fn there_is_no_wind_indoors() {
        let wind = WindSettings { speed: 6.0, from_dir: 1.0, turbulence: 0.5 };
        let room = clubhouse::stand().unwrap().pos + Vec3::Y;
        assert!((0..20).all(|t| wind_at(&wind, room, t as f64) == Vec3::ZERO));
        assert!(wind_at(&wind, room - Vec3::Z * 20.0, 1.0).length() > 2.0, "there is outside");
    }

    /// In a Q mode the throttle stick sets the climb rate, with the middle holding height: a
    /// closed throttle (the sim's idle) has to read as the middle, or the VTOL sinks to the ground.
    #[test]
    fn a_vtol_in_a_q_mode_idles_with_the_throttle_stick_centred() {
        let mut c = vtol();
        c.domain.sticks.throttle = 0.0;
        for mode in ["QHOVER", "QLOITER", "QSTABILIZE", "GUIDED"] {
            in_mode(&mut c, mode);
            assert_eq!(c.rc_channels()[2], 1500, "{mode}");
        }
        c.domain.sticks.throttle = 1.0;
        in_mode(&mut c, "QLOITER");
        assert_eq!(c.rc_channels()[2], 2000, "full throttle climbs");
    }

    /// A disarmed plane is armed with the throttle stick at the bottom (ArduPilot refuses with
    /// "Throttle (RC3) is not neutral" otherwise), so the idle of the keyboard is a closed throttle
    /// until the plane is armed, in a Q mode too.
    #[test]
    fn a_disarmed_vtol_in_a_q_mode_sends_the_throttle_closed() {
        let mut c = vtol();
        c.domain.sticks.throttle = 0.0;
        for mode in ["QHOVER", "QLOITER", "QSTABILIZE"] {
            c.ap.gcs = Some((Instant::now(), false, mode.into()));
            assert_eq!(c.rc_channels()[2], 1000, "{mode}, disarmed");
            in_mode(&mut c, mode);
            assert_eq!(c.rc_channels()[2], 1500, "{mode}, armed");
        }
    }

    /// In the fixed-wing modes the throttle is a throttle: closed is closed.
    #[test]
    fn a_vtol_in_a_fixed_wing_mode_has_a_plain_throttle() {
        let mut c = vtol();
        c.domain.sticks.throttle = 0.0;
        for mode in ["MANUAL", "CRUISE", "FBWA", "AUTO"] {
            in_mode(&mut c, mode);
            assert_eq!(c.rc_channels()[2], 1000, "{mode}");
        }
        // The mode isn't known (no console): the safe reading is a plain throttle.
        c.ap.gcs = None;
        assert_eq!(c.rc_channels()[2], 1000);
    }

    /// A real radio's throttle stick is where the pilot holds it: all the way down is all the way
    /// down (a descent in a Q mode), not the idle of the keyboard.
    #[test]
    fn a_radio_throttle_stick_goes_to_ardupilot_as_it_is() {
        let mut c = vtol();
        c.pilot_radio = true;
        in_mode(&mut c, "QLOITER");
        for (stick, pwm) in [(0.0, 1000), (0.5, 1500), (0.75, 1750), (1.0, 2000)] {
            c.domain.sticks.throttle = stick;
            assert_eq!(c.rc_channels()[2], pwm, "stick at {stick}");
        }
    }

    /// The radio's mode channel starts in its first position, QHOVER.
    #[test]
    fn a_vtol_starts_with_the_mode_switch_on_qhover() {
        let c = vtol();
        assert_eq!(c.rc_mode_name(c.ap.mode_index), "QHOVER");
        assert_eq!(simulation_aircraft::rc_mode_slot(c.rc_channels()[7]), c.ap.mode_index);
    }

    /// A radio switch for arm sends its position, not a toggle: up is armed, anything else is not.
    #[test]
    fn a_radio_arm_switch_sends_its_position() {
        let mut c = vtol();
        c.ap.arm_switch = true; // the keyboard's toggle says armed
        c.radio_arm = Some(false);
        assert_eq!(c.rc_channels()[4], 1100, "the radio's switch is down: the toggle doesn't count");
        c.radio_arm = Some(true);
        assert_eq!(c.rc_channels()[4], 1900);
        c.radio_arm = None;
        assert_eq!(c.rc_channels()[4], 1900, "without a radio switch the toggle decides");
    }

    /// The radio's mode channel goes to ArduPilot as it is: ArduPilot picks the mode from the band.
    #[test]
    fn a_radio_mode_channel_goes_through_as_it_is() {
        let mut c = vtol();
        for pwm in [1000, 1263, 1500, 1750, 2000] {
            c.radio_mode = Some(pwm);
            assert_eq!(c.rc_channels()[7], pwm);
        }
        c.radio_mode = None;
        assert_eq!(
            c.rc_channels()[7],
            simulation_aircraft::rc_mode_pwm(c.ap.mode_index),
            "without one, the mode key's slot"
        );
    }

    /// What the HUD shows of the switches is what ArduPilot is being sent, from the radio or the keys.
    #[test]
    fn the_hud_shows_the_switches_as_sent() {
        let mut c = vtol();
        assert_eq!((c.mode_switch_name(), c.arm_switch_is_on()), ("QHOVER", false));
        c.radio_mode = Some(1295);
        c.radio_arm = Some(true);
        assert_eq!((c.mode_switch_name(), c.arm_switch_is_on()), ("QLOITER", true));
        c.radio_mode = Some(2000);
        assert_eq!(c.mode_switch_name(), "QRTL");
    }

    /// The pulse width of each of the 16 outputs, all idle: what a disarmed autopilot sends.
    const IDLE: [u16; 16] =
        [1500, 1500, 1000, 1500, 1500, 1000, 1000, 1000, 1000, 1000, 1000, 1000, 1000, 1000, 1000, 1000];

    /// Steps your plane (as its autopilot's bridge does) and each computer pilot's (as theirs
    /// do), with every autopilot idle; returns the computer pilots' last JSON replies.
    fn run_ardupilot(c: &mut SimCore, seconds: f32) -> Vec<String> {
        let dt = 1.0 / 400.0;
        let mut replies = vec![String::new(); recreation_games::PILOTS.len()];
        for _ in 0..(seconds / dt) as usize {
            c.step_ardupilot(&IDLE, dt);
            for (i, r) in replies.iter_mut().enumerate() {
                *r = c.step_opponent(i, &IDLE, dt);
            }
        }
        replies
    }

    /// Channel `n` (1-based) of a JSON reply's RC block.
    fn rc_in(json: &str, n: usize) -> u16 {
        let key = format!("\"rc_{n}\":");
        let at = json.find(&key).unwrap() + key.len();
        json[at..].split(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap()
    }

    /// With ArduPilot, the computer pilots' planes are there before a game: on the field beside
    /// the pilot box, each answering its own autopilot, disarmed.
    #[test]
    fn with_ardupilot_the_computer_pilots_planes_answer_their_autopilots() {
        let mut c = vtol();
        let replies = run_ardupilot(&mut c, 1.0);
        for r in &replies {
            assert!(r.contains("\"position\""), "a sensor packet: {r}");
            assert_eq!(rc_in(r, 5), 1100, "arm switch off");
            assert_eq!(rc_in(r, 3), 1000, "throttle down");
        }
        assert_eq!(c.domain.parked.len(), recreation_games::PILOTS.len());
    }

    /// A game with ArduPilot doesn't restart anyone's autopilot (a restart takes a minute): your
    /// plane is carried to the pilot box, and the computer pilots fly with their autopilots.
    #[test]
    fn with_ardupilot_a_game_starts_without_restarting_the_autopilot() {
        let mut c = vtol();
        run_ardupilot(&mut c, 0.5);
        let resets = c.domain.resets;
        c.toggle_game(Kind::Race);
        assert_eq!(c.domain.resets, resets, "no restart");
        let g = c.domain.game.as_ref().unwrap();
        assert!(matches!(g.clock, Clock::CountingDown { .. }));
        assert!(g.opponent_params().flight_controller, "their planes are like yours, with a flight controller");
        assert!(c.domain.parked.is_empty(), "the game has their planes");
        c.toggle_game(Kind::Race);
        assert_eq!(c.domain.parked.len(), recreation_games::PILOTS.len(), "and gives them back");
    }

    /// Nobody arms before GO: your arm switch reaches ArduPilot only once the game is running.
    #[test]
    fn with_ardupilot_your_arm_switch_waits_for_go() {
        let mut c = vtol();
        run_ardupilot(&mut c, 0.5);
        c.toggle_game(Kind::Race);
        c.radio_arm = Some(true);
        assert_eq!(c.rc_channels()[4], 1100, "held off during the countdown");
        run_ardupilot(&mut c, recreation_games::COUNTDOWN + 3.0);
        assert!(
            matches!(c.domain.game.as_ref().unwrap().clock, Clock::Running { .. }),
            "{:?}",
            c.domain.game.as_ref().unwrap().clock
        );
        assert_eq!(c.rc_channels()[4], 1900, "at GO it goes through");
    }

    /// The same holds when the radio comes through the flight computer's UART.
    #[test]
    fn with_ardupilot_the_arm_switch_waits_for_go_on_the_uart_too() {
        let mut c = vtol();
        run_ardupilot(&mut c, 0.5);
        c.toggle_game(Kind::Race);
        let mut rc = [1500u16; 16];
        rc[4] = 1900;
        c.uart_rc = Some(rc);
        assert_eq!(c.rc_channels()[4], 1100, "held off during the countdown");
        run_ardupilot(&mut c, recreation_games::COUNTDOWN + 3.0);
        assert_eq!(c.rc_channels()[4], 1900, "at GO it goes through");
    }

    /// At GO the computer pilots put their arm switches on.
    #[test]
    fn with_ardupilot_the_computer_pilots_arm_at_go() {
        let mut c = vtol();
        run_ardupilot(&mut c, 0.5);
        c.toggle_game(Kind::Race);
        let before = run_ardupilot(&mut c, 1.0);
        assert!(before.iter().all(|r| rc_in(r, 5) == 1100));
        let after = run_ardupilot(&mut c, recreation_games::COUNTDOWN + 2.0);
        assert!(after.iter().all(|r| rc_in(r, 5) == 1900), "{after:?}");
    }

    /// FBWA's limits come from the plane's parameter files: later files win, as ArduPilot layers
    /// them, and ArduPlane's own defaults fill in the rest.
    #[test]
    fn fbwa_reads_its_limits_from_the_parameter_files() {
        let f = fbwa_from_parms(&["# a comment\nROLL_LIMIT_DEG 50\nPTCH_LIM_MAX_DEG 25", "PTCH_LIM_MAX_DEG 20\n"]);
        assert!((f.roll_limit.to_degrees() - 50.0).abs() < 1e-3);
        assert!((f.pitch_max.to_degrees() - 20.0).abs() < 1e-3, "the later file wins");
        assert!((f.pitch_min.to_degrees() + 25.0).abs() < 1e-3, "ArduPlane's default");
    }

    /// Flown from the sticks (`--direct`), a VTOL is a plane: its wing motors point forward and
    /// the lift rotor is off.
    #[test]
    fn a_vtol_flown_from_the_sticks_points_its_wing_motors_forward() {
        let mut c = vtol();
        c.domain.sticks.throttle = 0.8;
        let cmd = c.stick_commands(0.01);
        for m in &c.params.motors {
            if let Some(t) = m.tilt {
                assert_eq!(cmd.out[t.channel], 1.0, "tilt output {} is full forward", t.channel);
            } else {
                assert_eq!(cmd.out[m.channel], 0.0, "the lift rotor is off");
            }
        }
        assert!(cmd.out[simulation_aircraft::t1s_vtol::MOTOR_LEFT] > 0.7, "the wing motors take the throttle");
    }

    fn plain() -> SimCore {
        SimCore::new((simulation_aircraft::find("t1s-ranger").unwrap().params)(), vec![], false, 9002)
    }

    fn run(c: &mut SimCore, seconds: f32) {
        for _ in 0..(seconds * 600.0) as usize {
            c.step_standalone(1.0 / 600.0);
        }
    }

    /// G and T start a game with the plane back in the hand, on a fresh pack.
    #[test]
    fn a_game_starts_with_the_plane_in_hand_on_a_fresh_pack() {
        let mut c = plain();
        c.domain.state.phase = Phase::Flying;
        c.domain.state.pos.y += 30.0;
        c.domain.state.used_mah = 900.0;
        c.toggle_game(Kind::Race);
        assert!(c.domain.game.as_ref().is_some_and(|g| g.kind == Kind::Race));
        assert_eq!(c.domain.state.phase, Phase::Held);
        assert!(c.domain.state.carry.is_none(), "straight back in the hand");
        assert_eq!(c.domain.state.used_mah, 0.0);
    }

    /// The game waits for the takeoff, then counts down from the throw.
    #[test]
    fn the_game_starts_after_the_takeoff() {
        let mut c = plain();
        c.toggle_game(Kind::Race);
        run(&mut c, 8.0);
        assert_eq!(c.domain.game.as_ref().unwrap().clock, Clock::Waiting, "waiting while the plane is in the hand");
        assert!(c.domain.game.as_ref().unwrap().opponents.iter().all(|o| o.state.phase == Phase::Held));
        c.domain.sticks.throttle = 0.9;
        run(&mut c, 1.5);
        assert_ne!(c.domain.state.phase, Phase::Held, "the throw is allowed at once");
        assert!(matches!(c.domain.game.as_ref().unwrap().clock, Clock::CountingDown { .. }));
        run(&mut c, 6.0);
        assert!(matches!(c.domain.game.as_ref().unwrap().clock, Clock::Running { .. }));
    }

    /// The key of the game stops it; the other key switches to the other game.
    #[test]
    fn the_game_keys_start_switch_and_stop() {
        let mut c = plain();
        c.toggle_game(Kind::Race);
        c.toggle_game(Kind::Tag);
        assert!(c.domain.game.as_ref().is_some_and(|g| g.kind == Kind::Tag));
        c.toggle_game(Kind::Tag);
        assert!(c.domain.game.is_none());
        assert!(c.may_launch(), "free flight throws whenever");
    }

    /// The computer pilots fly on the same physics, stepped with the plane.
    #[test]
    fn the_opponents_fly_while_the_sim_runs() {
        let mut c = plain();
        c.toggle_game(Kind::Tag);
        c.domain.sticks.throttle = 0.9;
        run(&mut c, 12.0);
        let g = c.domain.game.as_ref().unwrap();
        assert!(
            g.opponents.iter().all(|o| o.state.phase == Phase::Flying),
            "{:?}",
            g.opponents.iter().map(|o| o.state.phase).collect::<Vec<_>>()
        );
    }

    /// The T1-S has no Q modes, whatever mode name it reports.
    #[test]
    fn the_plain_t1s_always_has_a_plain_throttle() {
        let mut c = SimCore::new((simulation_aircraft::find("t1s-ranger").unwrap().params)(), vec![], false, 9002);
        c.domain.sticks.throttle = 0.0;
        in_mode(&mut c, "QHOVER");
        assert_eq!(c.rc_channels()[2], 1000);
    }

    fn whoop() -> SimCore {
        SimCore::new(
            (simulation_aircraft::find("air65").expect("the Air65 II is a plane").params)(),
            vec![],
            false,
            9002,
        )
    }

    /// The whoop in level flight, 50 m up.
    fn whoop_in_the_air() -> SimCore {
        let mut c = whoop();
        c.set_arm_switch(true);
        run(&mut c, 0.1);
        c.domain.state.pos.y += 50.0;
        c.domain.sticks.throttle = 0.4;
        run(&mut c, 0.5);
        c
    }

    fn attitude(c: &SimCore) -> (f32, f32, f32) {
        let (r, p, h) = physics::euler(c.domain.state.rot);
        (r.to_degrees(), p.to_degrees(), h)
    }

    /// The whoop waits level on the ground in ANGLE, in still air, with no ArduPilot to start.
    #[test]
    fn the_whoop_waits_on_the_ground_in_angle() {
        let mut c = whoop();
        assert!(!c.params.flight_controller, "no ArduPilot");
        assert_eq!((c.domain.mode, c.domain.wind.speed, c.domain.wind.turbulence), (FlightMode::Angle, 0.0, 0.0));
        run(&mut c, 0.5);
        let at = c.domain.state.pos;
        run(&mut c, 5.0);
        assert_eq!(c.domain.state.phase, Phase::Flying);
        assert!(
            c.domain.state.on_ground && c.domain.state.pos.distance(at) < 0.02,
            "it moved {:.3} m",
            c.domain.state.pos.distance(at)
        );
    }

    /// The motors stay off until the whoop is armed, whatever the throttle, and stop when it is
    /// disarmed, in the air too. Armed, they idle.
    #[test]
    fn the_whoops_motors_are_off_unless_it_is_armed() {
        let off = |c: &SimCore| c.domain.last_cmd.out.iter().all(|&o| o == 0.0);
        let mut c = whoop();
        c.domain.sticks.throttle = 1.0;
        run(&mut c, 1.0);
        assert!(off(&c) && c.domain.state.on_ground, "disarmed at full throttle");
        c.domain.sticks.throttle = 0.0;
        c.set_arm_switch(true);
        run(&mut c, 0.5);
        let idle = c.params.betaflight.unwrap().idle;
        assert!(
            c.domain.armed && c.domain.last_cmd.out[..4].iter().all(|&o| (o - idle).abs() < 1e-6),
            "armed, the motors idle"
        );
        assert!(c.domain.state.on_ground && c.domain.state.vel.length() < 0.02);
        c.domain.sticks.throttle = 0.6;
        run(&mut c, 1.0);
        assert!(!c.domain.state.on_ground, "it lifts off");
        c.set_arm_switch(false);
        run(&mut c, 0.1);
        assert!(!c.domain.armed && off(&c), "disarmed in the air");
    }

    /// As with Betaflight, it does not arm with the throttle up: the switch has to go off, and on
    /// again with the throttle closed. The same after a reset with the switch still on.
    #[test]
    fn the_whoop_arms_only_as_the_switch_goes_on_with_the_throttle_closed() {
        let mut c = whoop();
        c.domain.sticks.throttle = 0.5;
        c.set_arm_switch(true);
        c.domain.sticks.throttle = 0.0;
        c.set_arm_switch(true);
        assert!(!c.domain.armed, "closing the throttle later does not arm it");
        c.set_arm_switch(false);
        c.set_arm_switch(true);
        assert!(c.domain.armed);
        c.reset();
        c.set_arm_switch(true);
        assert!(!c.domain.armed, "picked up, with the switch still on");
        c.set_arm_switch(false);
        c.set_arm_switch(true);
        assert!(c.domain.armed);
    }

    /// ACRO: full stick keeps rolling it, right over and round, and with the stick released it holds
    /// the attitude it has.
    #[test]
    fn the_whoop_flips_in_acro_and_holds_its_attitude() {
        let mut c = whoop_in_the_air();
        c.domain.mode = FlightMode::Acro;
        c.domain.sticks.roll = 1.0;
        let mut turned = 0.0;
        for _ in 0..600 {
            c.step_standalone(1.0 / 600.0);
            turned -= c.domain.state.omega.z.to_degrees() / 600.0;
        }
        assert!((560.0..700.0).contains(&turned), "it rolled {turned:.0} degrees in a second");
        c.domain.sticks.roll = 0.0;
        let mut c = whoop_in_the_air();
        c.domain.mode = FlightMode::Acro;
        c.domain.sticks.roll = 0.5;
        run(&mut c, 0.25);
        c.domain.sticks.roll = 0.0;
        run(&mut c, 0.3);
        let held = attitude(&c).0;
        assert!(held > 20.0, "it leans {held:.0}");
        run(&mut c, 0.7);
        assert!((attitude(&c).0 - held).abs() < 5.0, "{held:.0} became {:.0}", attitude(&c).0);
    }

    /// HORIZON: full stick flips it, as in ACRO, and with the stick released it becomes level, as in
    /// ANGLE.
    #[test]
    fn the_whoop_flips_in_horizon_and_levels_without_the_stick() {
        let mut c = whoop_in_the_air();
        c.domain.mode = FlightMode::Horizon;
        c.domain.sticks.pitch = -1.0;
        let mut upside_down = false;
        for _ in 0..600 {
            c.step_standalone(1.0 / 600.0);
            upside_down |= (c.domain.state.rot * Vec3::Y).y < -0.9;
        }
        assert!(upside_down, "it went over");
        c.domain.sticks.pitch = 0.0;
        run(&mut c, 1.2);
        let (roll, pitch, _) = attitude(&c);
        assert!(roll.abs() < 5.0 && pitch.abs() < 5.0, "{roll:.0} {pitch:.0}");
    }

    /// BETAFPV lists 4:30 to 5:00 for the Air65 II on 320 mAh, and reviewers get about 4 minutes on
    /// 300 mAh: some hovering, mostly brisk flying, and a full-throttle climb now and then.
    #[test]
    fn a_whoop_battery_lasts_four_to_five_minutes() {
        let mut c = whoop_in_the_air();
        c.domain.state.pos.y += 50.0;
        let (height, dt) = (c.domain.state.pos.y, 1.0 / 600.0);
        let mut t = 0.0f32;
        while t < 900.0 && c.domain.state.used_mah < c.params.battery_capacity_mah {
            let hold = (0.45 + 0.08 * (height - c.domain.state.pos.y) - 0.12 * c.domain.state.vel.y).clamp(0.0, 1.0);
            // Every 20 s: hover 5 s, cruise 10 s, go fast 4 s, climb 1 s.
            (c.domain.sticks.pitch, c.domain.sticks.throttle) = match t % 20.0 {
                0.0..5.0 => (0.0, hold),
                5.0..15.0 => (-0.5, hold),
                15.0..19.0 => (-0.75, hold),
                _ => (0.0, 1.0),
            };
            // Round and round, so that it stays near.
            c.domain.sticks.yaw = 0.3;
            c.step_standalone(dt);
            t += dt;
            assert_eq!(c.domain.state.phase, Phase::Flying, "after {t:.0} s: {}", c.domain.state.crash_reason);
        }
        assert!((4.0..5.0).contains(&(t / 60.0)), "the battery lasts {:.1} minutes", t / 60.0);
    }

    /// The Seeker 3 on Betaflight in level flight, 100 m up.
    fn seeker_in_the_air() -> SimCore {
        let params = (simulation_aircraft::find("seeker3-betaflight").expect("the Seeker 3 is a plane").params)();
        let mut c = SimCore::new(params, vec![], false, 9002);
        c.domain.wind = WindSettings { speed: 0.0, from_dir: 0.0, turbulence: 0.0 };
        c.set_arm_switch(true);
        run(&mut c, 0.1);
        c.domain.state.pos.y += 100.0;
        c.domain.sticks.throttle = 0.32;
        run(&mut c, 0.5);
        c
    }

    /// Flies the Seeker 3 until its battery is empty: the minutes, and the average current (A).
    /// `flight` gives the pitch stick, and whether the throttle is full, at a time.
    fn seeker_battery(flight: impl Fn(f32) -> (f32, bool)) -> (f32, f32) {
        let mut c = seeker_in_the_air();
        let (height, dt) = (c.domain.state.pos.y, 1.0 / 600.0);
        let (mut t, mut trim) = (0.0f32, 0.35f32);
        while t < 1800.0 && c.domain.state.used_mah < c.params.battery_capacity_mah {
            let (pitch, full) = flight(t);
            let climb = (0.5 * (height - c.domain.state.pos.y)).clamp(-4.0, 4.0) - c.domain.state.vel.y;
            if !full {
                trim = (trim + 0.1 * climb * dt).clamp(0.1, 0.9);
            }
            c.domain.sticks.pitch = pitch;
            c.domain.sticks.throttle = if full { 1.0 } else { (trim + 0.08 * climb).clamp(0.0, 1.0) };
            c.domain.sticks.yaw = 0.3;
            c.step_standalone(dt);
            t += dt;
            assert_eq!(c.domain.state.phase, Phase::Flying, "after {t:.0} s: {}", c.domain.state.crash_reason);
        }
        (t / 60.0, c.domain.state.used_mah * 3.6 / t)
    }

    /// Oscar Liang's review, on a 4S 850 mAh LiPo: 6 to 7 A and about 7 minutes in a gentle cruise,
    /// and 4 to 5 minutes of aggressive freestyle.
    #[test]
    fn a_seeker_battery_lasts_as_long_as_the_real_one() {
        let (cruise, amps) = seeker_battery(|_| (-0.5, false));
        println!("cruise: {cruise:.1} min at {amps:.1} A");
        assert!((6.0..7.0).contains(&amps) && (6.8..8.5).contains(&cruise), "cruise {cruise:.1} min at {amps:.1} A");
        // Every 10 s: hover 2 s, cruise 4 s, go fast 3 s, and a punch-out of 1 s.
        let (freestyle, amps) = seeker_battery(|t| match t % 10.0 {
            0.0..2.0 => (0.0, false),
            2.0..6.0 => (-0.5, false),
            6.0..9.0 => (-0.85, false),
            _ => (0.0, true),
        });
        println!("freestyle: {freestyle:.1} min at {amps:.1} A");
        assert!((4.0..5.0).contains(&freestyle), "freestyle {freestyle:.1} min at {amps:.1} A");
    }

    /// The same review: about 150 km/h in calm air. In ACRO at full throttle, leaned as far as
    /// holds the height.
    #[test]
    fn the_seeker_tops_out_at_about_150_km_per_hour() {
        let mut c = seeker_in_the_air();
        c.apply(&crate::replay::Input::Mode(FlightMode::Acro));
        let (height, mut trim, mut best) = (c.domain.state.pos.y, 65.0f32, 0.0f32);
        let dt = 1.0 / 600.0;
        for _ in 0..(15.0 / dt) as usize {
            let climb = (0.5 * (height - c.domain.state.pos.y)).clamp(-5.0, 5.0) - c.domain.state.vel.y;
            trim = (trim - 2.0 * climb * dt).clamp(40.0, 85.0);
            let want = (trim - 2.0 * climb).clamp(30.0, 88.0);
            let nose = c.domain.state.rot * Vec3::NEG_Z;
            let lean = -nose.y.asin().to_degrees();
            c.domain.sticks.pitch = (0.05 * (lean - want)).clamp(-1.0, 1.0);
            c.domain.sticks.throttle = 1.0;
            c.step_standalone(dt);
            if (c.domain.state.vel.y).abs() < 1.0 {
                best = best.max(c.domain.state.vel.length() * 3.6);
            }
        }
        println!("top speed {best:.0} km/h, lean {trim:.0}");
        assert!((140.0..160.0).contains(&best), "top speed {best:.0} km/h");
    }

    /// It hovers at about a third of the throttle, stands on its feet in the field's breeze, and
    /// lies on its battery upside down, where it cannot fly from.
    #[test]
    fn the_seeker_stands_in_the_breeze_and_hovers_at_a_third() {
        let params = (simulation_aircraft::find("seeker3-betaflight").unwrap().params)();
        let mut c = SimCore::new(params, vec![], false, 9002);
        assert!(c.domain.wind.speed > 0.0, "the whoop's still air is not for it");
        let from = c.domain.state.pos;
        run(&mut c, 3.0);
        let (moved, up) = (c.domain.state.pos - from, c.domain.state.rot * Vec3::Y);
        assert!(
            moved.length() < 0.005 && up.y > 0.999 && c.domain.state.on_ground,
            "it stays where it is put: {moved}, {up}"
        );
        let mut c = seeker_in_the_air();
        c.domain.sticks.throttle = 0.32;
        run(&mut c, 2.0);
        assert!(c.domain.state.vel.y.abs() < 3.0, "{:.1} m/s", c.domain.state.vel.y);
        c.set_arm_switch(false);
        c.domain.state.pos.y = terrain::ground_height(c.domain.state.pos.x, c.domain.state.pos.z) + 0.06;
        (c.domain.state.vel, c.domain.state.omega) = (Vec3::ZERO, Vec3::ZERO);
        c.domain.state.rot = bevy::math::Quat::from_rotation_z(std::f32::consts::PI);
        run(&mut c, 2.0);
        let above = c.domain.state.pos.y - terrain::ground_height(c.domain.state.pos.x, c.domain.state.pos.z);
        assert!(above > 0.02 && c.turned_over(), "it lies on its battery: {above:.3} m");
    }

    /// The manual's first flight, in the field's breeze: off its feet at 60 % throttle, a lean, level
    /// again, down to a gentle landing on its feet, and off.
    #[test]
    fn the_seeker_flies_the_first_flight_of_the_manual() {
        let params = (simulation_aircraft::find("seeker3-betaflight").unwrap().params)();
        let mut c = SimCore::new(params, vec![], false, 9002);
        c.set_arm_switch(true);
        run(&mut c, 0.5);
        assert!(c.domain.armed && c.domain.state.on_ground, "it idles on its feet");
        c.domain.sticks.throttle = 0.6;
        run(&mut c, 1.0);
        assert!(
            c.domain.state.phase == Phase::Flying && c.domain.state.vel.y > 3.0,
            "it climbs: {:.1} m/s",
            c.domain.state.vel.y
        );
        c.domain.sticks.roll = -0.5;
        run(&mut c, 0.6);
        assert!(attitude(&c).0 < -20.0, "it leans to the left: {:.0}", attitude(&c).0);
        c.domain.sticks.roll = 0.0;
        run(&mut c, 0.6);
        assert!(attitude(&c).0.abs() < 3.0, "it is level again: {:.0}", attitude(&c).0);
        for _ in 0..60 * 600 {
            let above = c.domain.state.pos.y - terrain::ground_height(c.domain.state.pos.x, c.domain.state.pos.z);
            let sink = -(0.5 * above).clamp(0.4, 4.0);
            c.domain.sticks.throttle = (0.31 + 0.1 * (sink - c.domain.state.vel.y)).clamp(0.0, 1.0);
            // Against the breeze, as a pilot does: it touches down without going sideways.
            let (v, heading) = (c.domain.state.vel, attitude(&c).2);
            let (sin, cos) = heading.sin_cos();
            c.domain.sticks.roll = (-0.15 * (v.x * cos + v.z * sin)).clamp(-0.5, 0.5);
            c.domain.sticks.pitch = (0.15 * (v.x * sin - v.z * cos)).clamp(-0.5, 0.5);
            c.step_standalone(1.0 / 600.0);
            if c.domain.state.on_ground {
                break;
            }
        }
        c.domain.sticks = Sticks::default();
        run(&mut c, 1.0);
        c.set_arm_switch(false);
        run(&mut c, 1.0);
        let up = c.domain.state.rot * Vec3::Y;
        assert!(
            c.domain.state.phase == Phase::Flying && c.domain.state.on_ground && up.y > 0.95,
            "{} {up}",
            c.domain.state.crash_reason
        );
    }

    /// The yaw stick turns the nose the way it points, with the props turning out too.
    #[test]
    fn the_seeker_turns_with_the_yaw_stick() {
        let mut c = seeker_in_the_air();
        c.domain.sticks.yaw = 0.5;
        run(&mut c, 0.5);
        assert!(c.domain.state.omega.y < -1.0, "nose to the right: {:.1} rad/s", c.domain.state.omega.y);
    }

    /// Every flight of a whoop starts on a fresh battery. A T1-S keeps its battery: V changes it.
    #[test]
    fn a_reset_fits_a_fresh_battery_in_the_whoop_only() {
        for (mut c, used) in [(whoop(), 0.0), (plain(), 200.0)] {
            c.domain.state.used_mah = 200.0;
            c.reset();
            assert_eq!(c.domain.state.used_mah, used);
        }
    }

    /// Full stick is the motors' full power: nothing limits the throttle.
    #[test]
    fn the_whoops_throttle_goes_to_all_the_power_it_has() {
        let mut c = whoop_in_the_air();
        assert!(c.domain.state.vel.y.abs() < 3.0, "about 40 % hovers: {:.1} m/s", c.domain.state.vel.y);
        c.domain.sticks.throttle = 1.0;
        run(&mut c, 0.5);
        for m in &c.params.motors {
            assert!(
                c.domain.last_cmd.out[m.channel] > 0.98,
                "motor {} at {}",
                m.channel,
                c.domain.last_cmd.out[m.channel]
            );
        }
        assert!(c.domain.state.vel.y > 8.0, "it shoots up: {:.1} m/s", c.domain.state.vel.y);
    }

    /// Stick forward leans it nose down, to 60 degrees, and it goes the way it faces; let go, it is
    /// level again. The same on the roll stick, and at any throttle.
    #[test]
    fn the_whoop_leans_with_the_stick_and_levels_without() {
        for throttle in [0.0, 0.4, 1.0] {
            let mut c = whoop_in_the_air();
            let ahead = c.domain.state.rot * Vec3::NEG_Z;
            c.domain.sticks.throttle = throttle;
            c.domain.sticks.pitch = -1.0;
            run(&mut c, 0.6);
            let (roll, pitch, _) = attitude(&c);
            assert!((pitch + 60.0).abs() < 6.0 && roll.abs() < 5.0, "throttle {throttle}: {roll:.0} {pitch:.0}");
            assert!(c.domain.state.vel.dot(ahead) > 0.0 || throttle == 0.0, "it goes forward");
            c.domain.sticks.pitch = 0.0;
            run(&mut c, 0.8);
            let (roll, pitch, _) = attitude(&c);
            assert!(roll.abs() < 4.0 && pitch.abs() < 4.0, "throttle {throttle}, let go: {roll:.0} {pitch:.0}");
            c.domain.sticks.roll = 1.0;
            run(&mut c, 0.6);
            let (roll, pitch, _) = attitude(&c);
            assert!((roll - 60.0).abs() < 6.0 && pitch.abs() < 5.0, "throttle {throttle}: {roll:.0} {pitch:.0}");
        }
    }

    /// Both sticks in the corner lean it no further than one: it never tips over.
    #[test]
    fn the_whoop_leans_no_further_in_the_corner() {
        let mut c = whoop_in_the_air();
        (c.domain.sticks.roll, c.domain.sticks.pitch) = (1.0, -1.0);
        for _ in 0..600 {
            c.step_standalone(1.0 / 600.0);
            let lean = (c.domain.state.rot * Vec3::Y).angle_between(Vec3::Y).to_degrees();
            assert!(lean < 72.0, "{lean:.0} degrees");
        }
    }

    /// Yaw right turns it clockwise, and it stays level.
    #[test]
    fn the_whoop_turns_with_the_yaw_stick() {
        let mut c = whoop_in_the_air();
        let before = attitude(&c).2;
        c.domain.sticks.yaw = 0.5;
        run(&mut c, 0.5);
        let (roll, pitch, after) = attitude(&c);
        let turned = wrap_deg(after - before);
        assert!((30.0..180.0).contains(&turned), "turned {turned:.0} degrees");
        assert!(roll.abs() < 8.0 && pitch.abs() < 8.0, "{roll:.0} {pitch:.0}");
    }

    /// The sim's own Betaflight stops the nose too, from a full turn, without a wag.
    #[test]
    fn the_whoop_stops_turning_without_a_wag() {
        let mut c = whoop_in_the_air();
        c.domain.sticks.yaw = 1.0;
        run(&mut c, 0.6);
        assert!(c.domain.state.omega.y < -9.0, "it turns fast: {:.1} rad/s", c.domain.state.omega.y);
        c.domain.sticks.yaw = 0.0;
        run(&mut c, 0.4);
        for _ in 0..50 {
            run(&mut c, 0.01);
            assert!(c.domain.state.omega.y.abs() < 0.5, "the nose still wags: {:.2} rad/s", c.domain.state.omega.y);
        }
    }

    /// Nobody throws a whoop: not with Space, and not with the throttle up as it is carried back.
    #[test]
    fn the_whoop_is_not_thrown() {
        let mut c = whoop();
        run(&mut c, 0.5);
        c.launch();
        run(&mut c, 1.0);
        assert!(c.domain.state.on_ground, "Space leaves it on the ground");
        c.domain.state.pos.x += 30.0;
        c.reset();
        c.domain.sticks.throttle = 0.9;
        for _ in 0..(8.0 * 600.0) as usize {
            c.step_standalone(1.0 / 600.0);
            assert_ne!(c.domain.state.phase, Phase::Launching);
        }
    }

    /// A firm landing is a bounce, not a crash, and the whoop does not go through the ground.
    #[test]
    fn the_whoop_survives_a_firm_landing() {
        let mut c = whoop();
        run(&mut c, 0.5);
        let rest = c.domain.state.pos.y;
        c.domain.state.pos.y += 0.3;
        c.domain.state.vel.y = -2.0;
        for _ in 0..(3.0 * 600.0) as usize {
            c.step_standalone(1.0 / 600.0);
            assert!(c.domain.state.pos.y > rest - 0.015, "{:.3} m into the ground", rest - c.domain.state.pos.y);
        }
        assert_eq!(c.domain.state.phase, Phase::Flying, "{}", c.domain.state.crash_reason);
        assert!(c.domain.state.on_ground && c.domain.state.vel.length() < 0.05);
    }

    /// Low rates scale the sticks: the whoop leans less.
    #[test]
    fn low_rates_lean_the_whoop_less() {
        let mut c = whoop_in_the_air();
        c.domain.high_rates = false;
        c.domain.sticks.roll = 1.0;
        run(&mut c, 0.6);
        assert!((attitude(&c).0 - 39.0).abs() < 5.0, "{:.0}", attitude(&c).0);
    }

    /// A rewind puts the flight controller's memory back too.
    #[test]
    fn the_whoop_flies_the_same_from_a_snapshot() {
        let mut c = whoop_in_the_air();
        (c.domain.sticks.roll, c.domain.sticks.yaw) = (0.7, 0.4);
        run(&mut c, 0.3);
        let snap = c.snapshot();
        run(&mut c, 1.0);
        let first = (c.domain.state.pos, c.domain.state.rot);
        c.restore(&snap);
        run(&mut c, 1.0);
        assert_eq!((c.domain.state.pos, c.domain.state.rot), first);
    }

    /// Runs the sim for `secs`, with the reset that `sim_update` gives it.
    fn run_on(c: &mut SimCore, secs: f32) {
        for _ in 0..(secs * 1000.0) as u32 {
            if c.reset_countdown() == Some(0.0) {
                c.apply(&crate::replay::Input::AutoReset);
            }
            c.step_standalone(1.0 / 1000.0);
        }
    }

    /// Crashed, the plane comes back by itself after 20 s, and does not go again until the
    /// throttle has been closed. The time stops with the sim.
    #[test]
    fn a_crashed_plane_comes_back_after_20_seconds() {
        let mut c = SimCore::new((simulation_aircraft::find("t1s-ranger").unwrap().params)(), vec![], false, 0);
        assert_eq!(c.reset_countdown(), None);
        c.domain.sticks.throttle = 1.0;
        c.domain.state.phase = Phase::Crashed;
        run_on(&mut c, 19.0);
        assert_eq!(c.domain.state.phase, Phase::Crashed);
        let left = c.reset_countdown().unwrap();
        assert!((0.9..1.1).contains(&left), "{left}");
        run_on(&mut c, 5.0);
        assert_eq!(c.domain.state.phase, Phase::Held, "back, and waiting with the throttle open");
        c.domain.sticks.throttle = 0.0;
        run_on(&mut c, 0.1);
        c.domain.sticks.throttle = 1.0;
        run_on(&mut c, 2.0);
        assert_eq!(c.domain.state.phase, Phase::Flying);
    }

    /// A quadcopter on its back: dropped on it from 10 cm, and still.
    fn on_its_back(name: &str) -> SimCore {
        let mut c = SimCore::new((simulation_aircraft::find(name).unwrap().params)(), vec![], false, 0);
        run_on(&mut c, 1.0);
        assert!(!c.turned_over(), "on its feet");
        c.domain.state.rot *= bevy::math::Quat::from_rotation_z(PI);
        c.domain.state.pos.y += 0.1;
        run_on(&mut c, 2.0);
        assert!(c.turned_over());
        c
    }

    /// A whoop on its back waits for its pilot, who turns it over with turtle mode, any way the
    /// stick can go. It disarms as the switch goes off, and then it flies again. No reset.
    #[test]
    fn turtle_mode_turns_a_quadcopter_over() {
        for name in ["air65", "seeker3-betaflight"] {
            for (roll, pitch) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.8, 0.8), (-0.8, 0.8)] {
                let mut c = on_its_back(name);
                run_on(&mut c, 60.0);
                assert!(c.turned_over() && c.reset_countdown().is_none(), "it waits");
                c.set_turtle_switch(true);
                run_on(&mut c, 0.2);
                assert!(!c.domain.armed && c.domain.last_cmd.out.iter().all(|&o| o == 0.0));
                c.set_arm_switch(true);
                c.domain.sticks.throttle = 1.0;
                run_on(&mut c, 0.5);
                assert!(
                    c.domain.flipping && c.domain.last_cmd.out.iter().all(|&o| o == 0.0),
                    "the throttle does nothing"
                );
                c.domain.sticks = Sticks { roll, pitch, ..Default::default() };
                let mut over = 0.0;
                while (c.domain.state.rot * Vec3::Y).y < 0.2 && over < 3.0 {
                    run_on(&mut c, 0.02);
                    over += 0.02;
                }
                c.domain.sticks = Sticks::default();
                run_on(&mut c, 2.0);
                let up = (c.domain.state.rot * Vec3::Y).y;
                assert!(
                    up > 0.9 && c.domain.state.on_ground,
                    "{name}, stick {roll} {pitch}: {up:.2} up after {over:.2} s"
                );
                assert_eq!((c.domain.state.phase, c.domain.resets), (Phase::Flying, 0));
                c.set_turtle_switch(false);
                assert!(!c.domain.armed && !c.domain.flipping, "the arm switch has to go off and on");
                c.set_arm_switch(false);
                c.set_arm_switch(true);
                c.domain.sticks.throttle = 0.6;
                run_on(&mut c, 1.0);
                assert!(
                    c.domain.armed && !c.domain.state.on_ground && c.domain.state.vel.y > 0.5,
                    "{name} flies again"
                );
            }
        }
    }

    /// In the air the turtle switch does nothing: it counts as the whoop arms.
    #[test]
    fn the_turtle_switch_does_nothing_in_the_air() {
        let mut c = whoop_in_the_air();
        c.set_turtle_switch(true);
        run(&mut c, 0.5);
        assert!(c.domain.armed && !c.domain.flipping && c.domain.last_cmd.out[..4].iter().all(|&o| o > 0.0));
        c.set_turtle_switch(false);
        assert!(c.domain.armed);
    }

    /// With an empty battery it cannot turn over: it comes back by itself.
    #[test]
    fn a_whoop_on_its_back_with_an_empty_battery_comes_back() {
        let mut c = on_its_back("air65");
        c.domain.state.used_mah = c.params.battery_capacity_mah;
        run_on(&mut c, 10.0);
        assert!(c.reset_countdown().is_some_and(|t| t < 12.0));
        run_on(&mut c, 14.0);
        assert_eq!(c.reset_countdown(), None);
        assert!((c.domain.state.rot * Vec3::Y).y > 0.9, "{:?}", c.domain.state.rot);
    }

    /// With ArduPilot, the arm switch of a radio counts again after a crash once it has been off.
    #[test]
    fn after_a_crash_ardupilot_does_not_arm_by_itself() {
        let mut c = vtol();
        (c.radio_arm, c.domain.sticks.throttle) = (Some(true), 0.8);
        assert_eq!(c.rc_channels()[4], 1900);
        c.apply(&crate::replay::Input::AutoReset);
        let step = |c: &mut SimCore| c.step_ardupilot(&[1000; 16], 0.001);
        step(&mut c);
        assert_eq!(c.rc_channels()[4], 1100);
        c.domain.sticks.throttle = 0.0;
        step(&mut c);
        assert_eq!(c.rc_channels()[4], 1100, "the switch is still on");
        c.radio_arm = Some(false);
        step(&mut c);
        c.radio_arm = Some(true);
        step(&mut c);
        assert_eq!(c.rc_channels()[4], 1900);
    }
}

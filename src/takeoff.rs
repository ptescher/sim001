//! What the pilot does to take off, or to turn a whoop over that lies on its back, step by step, in
//! the names of the switches, sticks and keys of the controller in their hands. The HUD lists the
//! steps until the plane flies.

use crate::betaflight_sitl;
use crate::sim::{SimCore, takeoff_height};
use crate::{betaflight, surface};
use bevy::input::gamepad::GamepadButton;
use simulation_physics::Phase;

/// What the pilot flies with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hands {
    #[default]
    Keyboard,
    Gamepad,
    Radio,
}

/// Where the throttle stick of a radio goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Down,
    Middle,
    Up,
}

/// What the pilot moves for a step: the picture lights it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// Any one of these keys.
    Keys(&'static [&'static str]),
    Pad(GamepadButton),
    /// The radio's throttle stick.
    Throttle(Level),
    /// The radio's switch SA, on or off.
    Sa(bool),
    /// The radio's switch SC (turtle mode), on or off.
    Sc(bool),
    /// The right stick, all the way to one side.
    Side,
    /// The radio's button SE on the shoulder, in (on) or out.
    Se(bool),
    /// A button of the six on the front of the radio, from 1.
    Mode(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub done: bool,
    pub control: Control,
    pub text: String,
}

/// A plane is back on the ground when it has stood there this long (s).
const LANDED: f64 = 2.0;
/// ArduPilot answers the arm switch within this time (s). After it, the switch has to go off and on.
const ANSWERS: f64 = 2.5;

/// Whether this flight has begun, from one frame to the next.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    /// The plane has taken off, and has not landed since.
    pub flown: bool,
    resets: u16,
    /// When (sim time) it came to stand on the ground, and when the arm switch went on in vain.
    still: Option<f64>,
    refused: Option<f64>,
}

/// How long it has been so, in sim time (which goes back in a rewind).
fn held(since: &mut Option<f64>, so: bool, now: f64) -> f64 {
    if !so {
        *since = None;
        return 0.0;
    }
    let from = since.get_or_insert(now);
    *from = from.min(now);
    now - *from
}

impl Watch {
    pub fn update(&mut self, c: &SimCore) {
        let s = &c.domain.state;
        let up = s.pos.y - surface::height(s.pos.x, s.pos.z) > takeoff_height(&c.params);
        let still = held(&mut self.still, s.on_ground && s.vel.length() < 0.5, s.time);
        let asked = c.ap.enabled && !c.domain.direct && c.arm_switch_is_on() && !ardupilot_armed(c);
        held(&mut self.refused, asked, s.time);
        if c.domain.resets != self.resets
            || s.phase == Phase::Held
            || still > LANDED
            || c.domain.flipping
            || c.turned_over()
        {
            self.flown = false;
        } else if s.phase == Phase::Launching || s.phase == Phase::Flying && !s.on_ground && up {
            self.flown = true;
        }
        self.resets = c.domain.resets;
    }

    /// The arm switch is on, and ArduPilot has not armed.
    fn refused(&self, now: f64) -> bool {
        self.refused.is_some_and(|t| now - t > ANSWERS)
    }
}

fn ardupilot_armed(c: &SimCore) -> bool {
    c.ap.vehicle().is_some_and(|(armed, _)| armed)
}

/// What the HUD shows before a flight.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub hands: Hands,
    /// What the steps are for.
    pub title: &'static str,
    /// What is in the way of the steps, over them.
    pub note: String,
    pub steps: Vec<Step>,
}

impl List {
    pub fn of(c: &SimCore, watch: &Watch, hands: Hands, quiet: Option<&str>) -> Self {
        let wait = wait(c, hands == Hands::Radio).map(|why| format!("WAIT: {why}"));
        let note = quiet.map(String::from).into_iter().chain(wait).collect::<Vec<_>>().join("\n");
        let title = if c.turned_over() || c.domain.flipping && !upright(c) {
            "UPSIDE DOWN: TURN IT OVER (R: RESET)"
        } else {
            "TO TAKE OFF"
        };
        Self { hands, title, note, steps: steps(c, watch, hands) }
    }

    /// The control of the next step.
    pub fn next(&self) -> Option<Control> {
        self.steps.iter().find(|s| !s.done).map(|s| s.control)
    }
}

/// It stands on its feet, near enough to arm.
fn upright(c: &SimCore) -> bool {
    (c.domain.state.rot * bevy::math::Vec3::Y).y > 0.7
}

/// What to wait for before the steps can work, if anything.
fn wait(c: &SimCore, radio: bool) -> Option<String> {
    if let Some(link) = &c.whoop_link {
        return match link.report() {
            None => Some("Betaflight is starting".into()),
            // The throttle and the switches are steps of their own, and so is turning it over.
            Some(r) => {
                use betaflight_sitl::{NOT_LEVEL, SWITCH, THROTTLE, TURTLE};
                let over = if c.turned_over() || c.domain.turtle { NOT_LEVEL } else { 0 };
                betaflight_sitl::refusal(r.refuses & !(THROTTLE | SWITCH | TURTLE | over), radio).map(Into::into)
            }
        };
    }
    if !c.ap.enabled || c.domain.direct {
        return None;
    }
    if !c.ap.connected {
        return Some(format!("Waiting for ArduPilot SITL on UDP {}\n(sim_vehicle.py -v ArduPlane -f JSON)", c.ap.port));
    }
    // Only the sim's own link to ArduPilot hears its pre-arm checks.
    let hears = c.ap.watch.rc.is_some();
    (hears && !c.ap.prearm_ok && !ardupilot_armed(c)).then(|| "ArduPilot is getting ready (about a minute)".into())
}

/// The steps from here to the air.
pub fn steps(c: &SimCore, watch: &Watch, hands: Hands) -> Vec<Step> {
    let mut steps: Vec<Step> = vec![];
    let mut step = |done: bool, (text, control): (&str, Control)| {
        steps.push(Step { done, control, text: text.into() });
    };
    let closed = c.domain.sticks.throttle < betaflight::CLOSED;
    let close = match hands {
        Hands::Keyboard => ("Throttle closed: press 0", Control::Keys(&["0"])),
        Hands::Gamepad => ("Throttle closed: press ZL", Control::Pad(GamepadButton::LeftTrigger2)),
        Hands::Radio => ("Throttle stick all the way down", Control::Throttle(Level::Down)),
    };

    if c.params.betaflight.is_some() {
        let off_first = match &c.whoop_link {
            Some(link) => {
                c.domain.arm_switch
                    && (link.blocked || link.report().is_some_and(|r| r.refuses & betaflight_sitl::SWITCH != 0))
            }
            // (B is a push button: one press does both.)
            None => c.domain.arm_switch && hands == Hands::Radio,
        };
        let sa = |on| match (hands, on) {
            (Hands::Radio, true) => ("Flip SA (arm, CH5) ON", Control::Sa(true)),
            (Hands::Radio, false) => ("Flip SA (arm, CH5) OFF", Control::Sa(false)),
            _ => arm_key(hands),
        };
        let sc = |on| match (hands, on) {
            (Hands::Radio, true) => ("Flip SC (turtle, CH7) ON", Control::Sc(true)),
            (Hands::Radio, false) => ("Flip SC (turtle, CH7) OFF", Control::Sc(false)),
            (Hands::Gamepad, true) => {
                ("Turtle mode on: press right on the D-pad", Control::Pad(GamepadButton::DPadRight))
            }
            (Hands::Gamepad, false) => {
                ("Turtle mode off: press right on the D-pad", Control::Pad(GamepadButton::DPadRight))
            }
            (Hands::Keyboard, true) => ("Turtle mode on: press F", Control::Keys(&["F"])),
            (Hands::Keyboard, false) => ("Turtle mode off: press F", Control::Keys(&["F"])),
        };
        step(closed || c.domain.armed, close);
        if c.turned_over() || c.domain.flipping && !upright(c) {
            // Turtle mode counts as it arms: armed without it, it disarms first. (F does that too.)
            if (c.domain.armed && !c.domain.flipping || off_first && !c.domain.armed) && hands == Hands::Radio {
                step(false, sa(false));
            }
            step(c.domain.turtle, sc(true));
            step(c.domain.flipping, sa(true));
            step(
                false,
                match hands {
                    Hands::Keyboard => ("Hold A or D until it goes over", Control::Keys(&["A", "D"])),
                    _ => ("Right stick all the way to one side, until it goes over", Control::Side),
                },
            );
            return steps;
        }
        if c.domain.turtle {
            step(false, sc(false));
        }
        if off_first && !c.domain.armed {
            step(false, sa(false));
        }
        step(c.domain.armed && !c.domain.flipping, sa(true));
        step(
            false,
            match hands {
                Hands::Keyboard => ("Lift off: press 3, or hold Shift", Control::Keys(&["3", "Shift"])),
                Hands::Gamepad => ("Lift off: hold ZR", Control::Pad(GamepadButton::RightTrigger2)),
                Hands::Radio => {
                    ("Lift off: throttle stick slowly up, to about the middle", Control::Throttle(Level::Middle))
                }
            },
        );
        return steps;
    }

    if c.ap.enabled && !c.domain.direct {
        let armed = ardupilot_armed(c);
        let mode = c.ap.vehicle().map_or(c.mode_switch_name(), |(_, m)| m);
        step(closed || armed, close);
        let hovers = c.params.motors.iter().any(|m| m.lift);
        // A mission takes off by itself, and so does GUIDED when it is told to.
        let own = matches!(mode, "AUTO" | "TAKEOFF" | "GUIDED");
        if hovers && !own {
            let first = c.rc_mode_name(0);
            let (text, control) = match hands {
                Hands::Radio if c.radio_mode.is_some() || c.uart_rc.is_some() => {
                    (format!("Mode {first}: press button 1 on the front of the radio"), Control::Mode(1))
                }
                Hands::Gamepad => (
                    format!("Mode {first}: press R until the HUD says {first}"),
                    Control::Pad(GamepadButton::RightTrigger),
                ),
                _ => (format!("Mode {first}: press N until the HUD says {first}"), Control::Keys(&["N"])),
            };
            step(matches!(mode, "QHOVER" | "QLOITER" | "QSTABILIZE"), (&text, control));
        }
        // A radio with no arm channel mapped leaves the arming to the key.
        let switch = hands == Hands::Radio && c.radio_arm.is_some();
        let arm_by = if hands == Hands::Radio { Hands::Keyboard } else { hands };
        if !armed && watch.refused(c.domain.state.time) {
            step(false, if switch { ("Arm switch SE (CH5) OFF", Control::Se(false)) } else { off_key(arm_by) });
        }
        step(armed, if switch { ("Arm switch SE (CH5) ON", Control::Se(true)) } else { arm_key(arm_by) });
        if own && hovers {
            return steps;
        }
        step(
            false,
            match (hovers, own, hands) {
                (true, _, Hands::Keyboard) => ("Take off: press 4, or hold Shift", Control::Keys(&["4", "Shift"])),
                (true, _, Hands::Gamepad) => ("Take off: hold ZR", Control::Pad(GamepadButton::RightTrigger2)),
                (true, _, Hands::Radio) => {
                    ("Take off: throttle stick up, past the middle", Control::Throttle(Level::Up))
                }
                (false, true, _) => {
                    ("Throw it: press SPACE. The motors start after the throw", Control::Keys(&["Space"]))
                }
                (false, false, _) => throw(hands),
            },
        );
        return steps;
    }

    // Flown from the sticks, it is a plane that is thrown.
    if c.domain.throttle_first {
        step(closed, close);
    }
    step(
        false,
        match (c.domain.state.phase == Phase::Held, hands) {
            (true, _) => throw(hands),
            (false, Hands::Gamepad) => ("Throw it: press B", Control::Pad(GamepadButton::South)),
            (false, _) => ("Throw it: press SPACE", Control::Keys(&["Space"])),
        },
    );
    steps
}

fn arm_key(hands: Hands) -> (&'static str, Control) {
    if hands == Hands::Gamepad {
        ("Arm: press L", Control::Pad(GamepadButton::LeftTrigger))
    } else {
        ("Arm: press B", Control::Keys(&["B"]))
    }
}

fn off_key(hands: Hands) -> (&'static str, Control) {
    if hands == Hands::Gamepad {
        ("Arm switch off: press L", Control::Pad(GamepadButton::LeftTrigger))
    } else {
        ("Arm switch off: press B", Control::Keys(&["B"]))
    }
}

fn throw(hands: Hands) -> (&'static str, Control) {
    match hands {
        Hands::Keyboard => ("Throw it: press 4 (throttle above 55 %)", Control::Keys(&["4"])),
        Hands::Gamepad => ("Throw it: hold ZR (throttle above 55 %)", Control::Pad(GamepadButton::RightTrigger2)),
        Hands::Radio => ("Throw it: throttle stick up, past 55 %", Control::Throttle(Level::Up)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn sim(aircraft: &str, ardupilot: bool) -> SimCore {
        SimCore::new((simulation_aircraft::find(aircraft).unwrap().params)(), vec![], ardupilot, 9002)
    }

    /// The step that the arrow is at.
    fn next(c: &SimCore, w: &Watch, hands: Hands) -> String {
        steps(c, w, hands).into_iter().find(|s| !s.done).map(|s| s.text).unwrap_or_default()
    }

    #[test]
    fn the_whoops_steps_follow_the_switches_of_the_radio() {
        let (mut c, w) = (sim("air65", false), Watch::default());
        c.domain.sticks.throttle = 0.5;
        assert_eq!(next(&c, &w, Hands::Radio), "Throttle stick all the way down");
        // The switch went on with the throttle open: it has to go off first.
        c.set_arm_switch(true);
        c.domain.sticks.throttle = 0.0;
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) OFF");
        c.set_arm_switch(false);
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) ON");
        assert_eq!(next(&c, &w, Hands::Keyboard), "Arm: press B");
        assert_eq!(next(&c, &w, Hands::Gamepad), "Arm: press L");
        c.set_arm_switch(true);
        assert!(next(&c, &w, Hands::Radio).starts_with("Lift off"));
        assert_eq!(steps(&c, &w, Hands::Radio).iter().map(|s| s.done).collect::<Vec<_>>(), [true, true, false]);
    }

    /// On its back, the steps are to turn it over, and then to take off again.
    #[test]
    fn the_steps_turn_a_whoop_over() {
        let mut c = sim("air65", false);
        let w = Watch::default();
        c.set_arm_switch(true);
        (c.domain.state.phase, c.domain.state.on_ground) = (Phase::Flying, true);
        c.domain.state.rot *= bevy::math::Quat::from_rotation_z(std::f32::consts::PI);
        c.domain.sticks.throttle = 0.6;
        assert_eq!(List::of(&c, &w, Hands::Radio, None).title, "UPSIDE DOWN: TURN IT OVER (R: RESET)");
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) OFF");
        assert_eq!(next(&c, &w, Hands::Keyboard), "Turtle mode on: press F");
        c.set_arm_switch(false);
        assert_eq!(next(&c, &w, Hands::Radio), "Throttle stick all the way down");
        c.domain.sticks.throttle = 0.0;
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SC (turtle, CH7) ON");
        c.set_turtle_switch(true);
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) ON");
        c.set_arm_switch(true);
        assert_eq!(next(&c, &w, Hands::Radio), "Right stick all the way to one side, until it goes over");
        assert_eq!(next(&c, &w, Hands::Keyboard), "Hold A or D until it goes over");
        // Over: turtle mode off, and then as for every flight.
        c.domain.state.rot = bevy::math::Quat::IDENTITY;
        assert_eq!(List::of(&c, &w, Hands::Radio, None).title, "TO TAKE OFF");
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SC (turtle, CH7) OFF");
        c.set_turtle_switch(false);
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) OFF");
        c.set_arm_switch(false);
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) ON");
        c.set_arm_switch(true);
        assert!(next(&c, &w, Hands::Radio).starts_with("Lift off"));
    }

    /// The real Betaflight does not arm on its back, but in turtle mode: that is no reason to wait.
    #[test]
    fn on_its_back_betaflight_waits_for_turtle_mode_and_not_for_the_pilot() {
        let mut c = sim("air65", false);
        c.whoop_link = Some(Default::default());
        let report = |refuses| betaflight_sitl::Report { armed: false, mode: crate::sim::FlightMode::Angle, refuses };
        c.whoop_reports(report(betaflight_sitl::NOT_LEVEL));
        assert!(wait(&c, true).is_some(), "held at an angle");
        (c.domain.state.phase, c.domain.state.on_ground) = (Phase::Flying, true);
        c.domain.state.rot *= bevy::math::Quat::from_rotation_z(std::f32::consts::PI);
        assert_eq!(wait(&c, true), None);
    }

    /// Each step knows the control that the picture lights: on the radio, the gamepad or a key.
    #[test]
    fn each_step_has_the_control_to_draw() {
        let next = |c: &SimCore, w: &Watch, hands| steps(c, w, hands).into_iter().find(|s| !s.done).unwrap().control;
        let (mut c, w) = (sim("air65", false), Watch::default());
        c.domain.sticks.throttle = 0.5;
        assert_eq!(next(&c, &w, Hands::Radio), Control::Throttle(Level::Down));
        assert_eq!(next(&c, &w, Hands::Gamepad), Control::Pad(GamepadButton::LeftTrigger2));
        assert_eq!(next(&c, &w, Hands::Keyboard), Control::Keys(&["0"]));
        c.domain.sticks.throttle = 0.0;
        assert_eq!(next(&c, &w, Hands::Radio), Control::Sa(true));
        assert_eq!(next(&c, &w, Hands::Gamepad), Control::Pad(GamepadButton::LeftTrigger));
        assert_eq!(next(&c, &w, Hands::Keyboard), Control::Keys(&["B"]));
        c.set_arm_switch(true);
        assert_eq!(next(&c, &w, Hands::Radio), Control::Throttle(Level::Middle));
        assert_eq!(next(&c, &w, Hands::Keyboard), Control::Keys(&["3", "Shift"]));

        let mut c = sim("t1s-vtol", true);
        c.radio_mode = Some(1500);
        c.ap.gcs = Some((Instant::now(), false, "FBWA".into()));
        assert_eq!(next(&c, &w, Hands::Radio), Control::Mode(1));
        c.ap.gcs = Some((Instant::now(), false, "QHOVER".into()));
        // No arm channel is mapped on this radio: the key arms.
        assert_eq!(next(&c, &w, Hands::Radio), Control::Keys(&["B"]));
        c.radio_arm = Some(false);
        assert_eq!(next(&c, &w, Hands::Radio), Control::Se(true));
    }

    #[test]
    fn betaflights_own_reasons_come_as_a_wait() {
        let (mut c, w) = (sim("air65", false), Watch::default());
        c.whoop_link = Some(Default::default());
        assert_eq!(wait(&c, true).unwrap(), "Betaflight is starting");
        let report = |refuses| betaflight_sitl::Report { armed: false, mode: crate::sim::FlightMode::Angle, refuses };
        c.whoop_reports(report(1 << 8));
        assert!(wait(&c, true).unwrap().starts_with("It is not level"));
        c.domain.arm_switch = true;
        c.whoop_reports(report(betaflight_sitl::SWITCH));
        assert_eq!(wait(&c, true), None, "a step, not a wait");
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) OFF");
    }

    #[test]
    fn the_vtols_steps_are_ardupilots() {
        let (mut c, mut w) = (sim("t1s-vtol", true), Watch::default());
        assert!(wait(&c, true).unwrap().contains("Waiting for ArduPilot"));
        c.ap.connected = true;
        c.ap.watch.rc = Some([1500; 8]);
        assert!(wait(&c, true).unwrap().contains("getting ready"));
        c.ap.prearm_ok = true;
        assert_eq!(wait(&c, true), None);
        (c.radio_arm, c.radio_mode) = (Some(false), Some(1500));
        c.ap.gcs = Some((Instant::now(), false, "FBWA".into()));
        assert_eq!(next(&c, &w, Hands::Radio), "Mode QHOVER: press button 1 on the front of the radio");
        c.ap.gcs = Some((Instant::now(), false, "QHOVER".into()));
        assert_eq!(next(&c, &w, Hands::Radio), "Arm switch SE (CH5) ON");
        assert_eq!(next(&c, &w, Hands::Keyboard), "Arm: press B");
        // On, and no answer: at first it waits, and then the switch has to go off and on.
        c.radio_arm = Some(true);
        w.update(&c);
        assert_eq!(next(&c, &w, Hands::Radio), "Arm switch SE (CH5) ON");
        c.domain.state.time += 3.0;
        w.update(&c);
        assert_eq!(next(&c, &w, Hands::Radio), "Arm switch SE (CH5) OFF");
        c.ap.gcs = Some((Instant::now(), true, "QHOVER".into()));
        w.update(&c);
        assert!(next(&c, &w, Hands::Radio).starts_with("Take off: throttle stick up"));
    }

    #[test]
    fn a_plain_plane_is_thrown() {
        let (c, w) = (sim("t1s-ranger", false), Watch::default());
        assert_eq!(steps(&c, &w, Hands::Keyboard).len(), 1);
        assert!(next(&c, &w, Hands::Radio).contains("55 %"));
    }

    /// The steps go when the plane flies, and come back when it has landed or was reset.
    #[test]
    fn the_steps_go_when_it_flies() {
        const DT: f32 = 1.0 / 1000.0;
        let (mut c, mut w) = (sim("air65", false), Watch::default());
        let mut run = |c: &mut SimCore, secs: f32, throttle: f32| {
            c.domain.sticks.throttle = throttle;
            for _ in 0..(secs / DT) as u32 {
                c.step_standalone(DT);
                w.update(c);
            }
            w.flown
        };
        assert!(!run(&mut c, 3.0, 0.0), "on the ground");
        c.set_arm_switch(true);
        assert!(!run(&mut c, 1.0, 0.0), "armed, on the ground");
        assert!(run(&mut c, 1.0, 0.5), "in the air");
        c.reset();
        assert!(!run(&mut c, 0.1, 0.0), "reset");
    }
}

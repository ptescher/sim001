//! What the pilot does to take off, step by step, in the names of the switches, sticks and keys
//! of the controller in their hands. The HUD lists the steps until the plane flies.

use crate::betaflight_sitl;
use crate::sim::{SimCore, takeoff_height};
use crate::{betaflight, terrain};
use simulation_physics::Phase;

/// What the pilot flies with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hands {
    Keyboard,
    Gamepad,
    Radio,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub done: bool,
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
        let s = &c.state;
        let up = s.pos.y - terrain::ground_height(s.pos.x, s.pos.z) > takeoff_height(&c.params);
        let still = held(&mut self.still, s.on_ground && s.vel.length() < 0.5, s.time);
        let asked = c.ap.enabled && !c.direct && c.arm_switch_is_on() && !ardupilot_armed(c);
        held(&mut self.refused, asked, s.time);
        if c.resets != self.resets || s.phase == Phase::Held || still > LANDED {
            self.flown = false;
        } else if s.phase == Phase::Launching || s.phase == Phase::Flying && !s.on_ground && up {
            self.flown = true;
        }
        self.resets = c.resets;
    }

    /// The arm switch is on, and ArduPilot has not armed.
    fn refused(&self, now: f64) -> bool {
        self.refused.is_some_and(|t| now - t > ANSWERS)
    }
}

fn ardupilot_armed(c: &SimCore) -> bool {
    c.ap.vehicle().is_some_and(|(armed, _)| armed)
}

/// What to wait for before the steps can work, if anything.
fn wait(c: &SimCore, radio: bool) -> Option<String> {
    if let Some(link) = &c.whoop_link {
        return match link.report() {
            None => Some("Betaflight is starting".into()),
            // The throttle and the arm switch are steps of their own.
            Some(r) => {
                betaflight_sitl::refusal(r.refuses & !(betaflight_sitl::THROTTLE | betaflight_sitl::SWITCH), radio)
                    .map(Into::into)
            }
        };
    }
    if !c.ap.enabled || c.direct {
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
    let mut step = |done: bool, text: &str| steps.push(Step { done, text: text.into() });
    let closed = c.sticks.throttle < betaflight::CLOSED;
    let close = match hands {
        Hands::Keyboard => "Throttle closed: press 0",
        Hands::Gamepad => "Throttle closed: press ZL",
        Hands::Radio => "Throttle stick all the way down",
    };

    if c.params.betaflight.is_some() {
        let off_first = match &c.whoop_link {
            Some(link) => {
                c.arm_switch
                    && (link.blocked || link.report().is_some_and(|r| r.refuses & betaflight_sitl::SWITCH != 0))
            }
            // (B is a push button: one press does both.)
            None => c.arm_switch && hands == Hands::Radio,
        };
        step(closed || c.armed, close);
        if off_first && !c.armed {
            step(false, if hands == Hands::Radio { "Flip SA (arm, CH5) OFF" } else { arm_key(hands) });
        }
        step(c.armed, if hands == Hands::Radio { "Flip SA (arm, CH5) ON" } else { arm_key(hands) });
        step(
            false,
            match hands {
                Hands::Keyboard => "Lift off: press 3, or hold Shift",
                Hands::Gamepad => "Lift off: hold ZR",
                Hands::Radio => "Lift off: throttle stick slowly up, to about the middle",
            },
        );
        return steps;
    }

    if c.ap.enabled && !c.direct {
        let armed = ardupilot_armed(c);
        let mode = c.ap.vehicle().map_or(c.mode_switch_name(), |(_, m)| m);
        step(closed || armed, close);
        let hovers = c.params.motors.iter().any(|m| m.lift);
        // A mission takes off by itself, and so does GUIDED when it is told to.
        let own = matches!(mode, "AUTO" | "TAKEOFF" | "GUIDED");
        if hovers && !own {
            let first = c.rc_mode_name(0);
            step(
                matches!(mode, "QHOVER" | "QLOITER" | "QSTABILIZE"),
                &match hands {
                    Hands::Radio if c.radio_mode.is_some() || c.uart_rc.is_some() => {
                        format!("Mode {first}: press button 1 on the front of the radio")
                    }
                    Hands::Gamepad => format!("Mode {first}: press R until the HUD says {first}"),
                    _ => format!("Mode {first}: press N until the HUD says {first}"),
                },
            );
        }
        // A radio with no arm channel mapped leaves the arming to the key.
        let switch = hands == Hands::Radio && c.radio_arm.is_some();
        let arm_by = if hands == Hands::Radio { Hands::Keyboard } else { hands };
        if !armed && watch.refused(c.state.time) {
            step(false, if switch { "Arm switch SE (CH5) OFF" } else { off_key(arm_by) });
        }
        step(armed, if switch { "Arm switch SE (CH5) ON" } else { arm_key(arm_by) });
        if own && hovers {
            return steps;
        }
        step(
            false,
            match (hovers, own, hands) {
                (true, _, Hands::Keyboard) => "Take off: press 4, or hold Shift",
                (true, _, Hands::Gamepad) => "Take off: hold ZR",
                (true, _, Hands::Radio) => "Take off: throttle stick up, past the middle",
                (false, true, _) => "Throw it: press SPACE. The motors start after the throw",
                (false, false, _) => throw(hands),
            },
        );
        return steps;
    }

    // Flown from the sticks, it is a plane that is thrown.
    if c.throttle_first {
        step(closed, close);
    }
    step(
        false,
        match (c.state.phase == Phase::Held, hands) {
            (true, _) => throw(hands),
            (false, Hands::Gamepad) => "Throw it: press B",
            (false, _) => "Throw it: press SPACE",
        },
    );
    steps
}

fn arm_key(hands: Hands) -> &'static str {
    if hands == Hands::Gamepad { "Arm: press L" } else { "Arm: press B" }
}

fn off_key(hands: Hands) -> &'static str {
    if hands == Hands::Gamepad { "Arm switch off: press L" } else { "Arm switch off: press B" }
}

fn throw(hands: Hands) -> &'static str {
    match hands {
        Hands::Keyboard => "Throw it: press 4 (throttle above 55 %)",
        Hands::Gamepad => "Throw it: hold ZR (throttle above 55 %)",
        Hands::Radio => "Throw it: throttle stick up, past 55 %",
    }
}

/// The list, as the HUD shows it: an arrow at the next step, and OK at the ones done.
pub fn text(c: &SimCore, watch: &Watch, hands: Hands) -> String {
    let mut lines = vec![];
    if let Some(why) = wait(c, hands == Hands::Radio) {
        lines.push(format!("WAIT: {why}\n"));
    }
    lines.push("TO TAKE OFF".to_string());
    let steps = steps(c, watch, hands);
    let next = steps.iter().position(|s| !s.done);
    for (i, s) in steps.iter().enumerate() {
        let mark = if s.done {
            "OK  "
        } else if next == Some(i) {
            ">>  "
        } else {
            ""
        };
        lines.push(format!("{mark}{}. {}", i + 1, s.text));
    }
    lines.join("\n")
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
        c.sticks.throttle = 0.5;
        assert_eq!(next(&c, &w, Hands::Radio), "Throttle stick all the way down");
        // The switch went on with the throttle open: it has to go off first.
        c.set_arm_switch(true);
        c.sticks.throttle = 0.0;
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) OFF");
        c.set_arm_switch(false);
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) ON");
        assert_eq!(next(&c, &w, Hands::Keyboard), "Arm: press B");
        assert_eq!(next(&c, &w, Hands::Gamepad), "Arm: press L");
        c.set_arm_switch(true);
        assert!(next(&c, &w, Hands::Radio).starts_with("Lift off"));
        assert!(text(&c, &w, Hands::Radio).contains("OK  2. Flip SA"));
    }

    #[test]
    fn betaflights_own_reasons_come_as_a_wait() {
        let (mut c, w) = (sim("air65", false), Watch::default());
        c.whoop_link = Some(Default::default());
        assert!(text(&c, &w, Hands::Radio).starts_with("WAIT: Betaflight is starting"));
        let report = |refuses| betaflight_sitl::Report { armed: false, mode: crate::sim::FlightMode::Angle, refuses };
        c.whoop_reports(report(1 << 8));
        assert!(text(&c, &w, Hands::Radio).starts_with("WAIT: It is not level"));
        c.arm_switch = true;
        c.whoop_reports(report(betaflight_sitl::SWITCH));
        assert!(text(&c, &w, Hands::Radio).starts_with("TO TAKE OFF"), "a step, not a wait");
        assert_eq!(next(&c, &w, Hands::Radio), "Flip SA (arm, CH5) OFF");
    }

    #[test]
    fn the_vtols_steps_are_ardupilots() {
        let (mut c, mut w) = (sim("t1s-vtol", true), Watch::default());
        assert!(text(&c, &w, Hands::Radio).contains("Waiting for ArduPilot"));
        c.ap.connected = true;
        c.ap.watch.rc = Some([1500; 8]);
        assert!(text(&c, &w, Hands::Radio).contains("getting ready"));
        c.ap.prearm_ok = true;
        assert!(text(&c, &w, Hands::Radio).starts_with("TO TAKE OFF"));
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
        c.state.time += 3.0;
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
            c.sticks.throttle = throttle;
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

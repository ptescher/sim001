//! The whoop's flight controller: small versions of Betaflight's ANGLE, HORIZON and ACRO, with the
//! switches of its stock setup. In ANGLE the sticks set a lean and a yaw rate, and an outer loop
//! turns the lean error into body rates; in ACRO the sticks set the body rates; HORIZON goes from
//! the one to the other as the stick moves out. An inner loop turns the rate error into angular
//! acceleration, and the mixer that into the thrust of each motor. As with
//! Betaflight's air mode, the motors keep the whoop level at any throttle: when a motor has no
//! more to give, the others make room.

use crate::replay::Input;
use crate::sim::{FlightMode, SimCore, Sticks};
use bevy::math::{Quat, Vec3};
use simulation_aircraft::{ActuatorCommands, AircraftParams, Betaflight};
use simulation_physics::FlightState;
use visualization_pads::input::AuxChannels;

/// Rate asked for per lean error (1/s), and its limit (rad/s).
const LEVEL: f32 = 9.0;
const MAX_RATE: f32 = 12.0;
/// Angular acceleration per rate error (1/s), and per its integral (1/s²), with the integral's limit (rad/s²).
const RATE_P: f32 = 28.0;
const RATE_I: f32 = 60.0;
const MAX_I: f32 = 40.0;
/// The throttle is closed below this (Betaflight's `min_check`, 1050 µs): it arms, and on the
/// ground the motors only idle.
pub const CLOSED: f32 = 0.05;

/// The arm switch is on (AUX1, channel 5, in µs).
pub fn arm_switch(ch5: u16) -> bool {
    (1700..2100).contains(&ch5)
}

/// The flight mode that AUX2 (channel 6, in µs) picks.
pub fn mode(ch6: u16) -> FlightMode {
    match ch6 {
        900..1300 => FlightMode::Angle,
        1300..1700 => FlightMode::Horizon,
        // No mode is Betaflight's rate mode.
        _ => FlightMode::Acro,
    }
}

/// Turtle mode is on (AUX3, channel 7, in µs).
pub fn turtle_switch(ch7: u16) -> bool {
    (1700..2100).contains(&ch7)
}

/// The beeper is on (AUX4, channel 8, in µs).
pub fn beeper(ch8: u16) -> bool {
    (1700..2100).contains(&ch8)
}

/// What Betaflight's telemetry calls the mode. No mode is `AIR`: air mode is on, as it is in the
/// stock setup.
pub fn telemetry_name(m: FlightMode) -> &'static str {
    match m {
        FlightMode::Angle => "ANGL",
        FlightMode::Horizon => "HOR",
        _ => "AIR",
    }
}

/// The sticks and switches in the channels (µs) that the radio sends on its serial line, or `None`
/// while the line is quiet. The order is Betaflight's: roll, pitch, throttle, yaw. CH2 high is the
/// stick forward.
pub fn receive(rc: &[u16; 16]) -> Option<(Sticks, AuxChannels)> {
    // A radio's throttle never goes this low: the flight computer has lost the link.
    if rc[2] <= aviation_computer::FAILSAFE_THROTTLE {
        return None;
    }
    let axis = |us: u16| ((us as f32 - 1500.0) / 500.0).clamp(-1.0, 1.0);
    let sticks = Sticks {
        roll: axis(rc[0]),
        pitch: axis(3000 - rc[1].min(3000)),
        throttle: ((rc[2] as f32 - 1000.0) / 1000.0).clamp(0.0, 1.0),
        yaw: axis(rc[3]),
    };
    Some((sticks, AuxChannels { ch5: rc[4], ch6: rc[5], ch7: rc[6], ch8: rc[7] }))
}

/// What the radio's switches change now. The radio decides while it flies; when it goes
/// (`had_radio`: it was there a moment ago), the whoop disarms, as when the real one loses its link.
pub fn follow(c: &SimCore, aux: Option<AuxChannels>, had_radio: bool) -> Vec<Input> {
    let mut inputs = vec![];
    match aux {
        Some(aux) => {
            // The mode first: it arms in the mode that the switch shows.
            if mode(aux.ch6) != c.wanted_mode() {
                inputs.push(Input::Mode(mode(aux.ch6)));
            }
            // And turtle mode: it counts as the whoop arms.
            if turtle_switch(aux.ch7) != c.domain.turtle {
                inputs.push(Input::TurtleSwitch(turtle_switch(aux.ch7)));
            }
            if arm_switch(aux.ch5) != c.domain.arm_switch {
                inputs.push(Input::ArmSwitch(arm_switch(aux.ch5)));
            }
        }
        None if had_radio && c.domain.arm_switch => inputs.push(Input::ArmSwitch(false)),
        None => {}
    }
    inputs
}

/// The next mode in the order of AUX2, for the keyboard.
pub fn next_mode(m: FlightMode) -> FlightMode {
    match m {
        FlightMode::Angle => FlightMode::Horizon,
        FlightMode::Horizon => FlightMode::Acro,
        _ => FlightMode::Angle,
    }
}

/// The rate loop's integral (rad/s², body frame): the only thing the controller remembers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Memory(Vec3);

/// The attitude without its heading: `rot` is the heading and then this.
fn split_heading(rot: Quat) -> (Quat, Quat) {
    let twist = Quat::from_xyzw(0.0, rot.y, 0.0, rot.w);
    // Upside down there is no telling: take the heading as it comes.
    let heading = if twist.length_squared() > 1e-6 { twist.normalize() } else { Quat::IDENTITY };
    (heading, heading.inverse() * rot)
}

/// One step of an armed whoop in `mode`: `rate` scales the sticks (the sim's high and low rates).
#[allow(clippy::too_many_arguments)]
pub fn fly(
    mode: FlightMode,
    bf: &Betaflight,
    p: &AircraftParams,
    s: &FlightState,
    sticks: &Sticks,
    rate: f32,
    memory: &mut Memory,
    dt: f32,
) -> ActuatorCommands {
    let throttle = sticks.throttle.clamp(0.0, 1.0);
    if s.on_ground && throttle < CLOSED {
        *memory = Memory::default();
        let mut c = ActuatorCommands::default();
        for m in &p.motors {
            c.out[m.channel] = bf.idle;
        }
        return c;
    }
    // Body axes: +X right, +Y up, +Z back. Nose up is about +X, right wing down about -Z, and the
    // nose to the right about -Y.
    let stick = Vec3::new(sticks.pitch, 0.0, -sticks.roll).clamp_length_max(1.0);
    let want = Quat::from_scaled_axis(stick * bf.angle_limit * rate);
    let (_, lean) = split_heading(s.rot);
    let mut error = lean.inverse() * want;
    if error.w < 0.0 {
        error = -error;
    }
    let mut target = (error.to_scaled_axis() * LEVEL).clamp_length_max(MAX_RATE);
    // Betaflight's "actual" rates: gentle round the centre, fast at the end.
    let turn = |x: f32| {
        let x = x.clamp(-1.0, 1.0);
        (x * bf.rate_centre + x * x.abs() * (bf.rate_max - bf.rate_centre)) * rate
    };
    target += s.rot.inverse() * Vec3::Y * -turn(sticks.yaw);
    // How much of the stick is a turn rate, and not a lean.
    let acro = match mode {
        FlightMode::Acro => 1.0,
        FlightMode::Horizon => sticks.roll.abs().max(sticks.pitch.abs()).min(1.0),
        _ => 0.0,
    };
    target = target.lerp(Vec3::new(turn(sticks.pitch), -turn(sticks.yaw), -turn(sticks.roll)), acro);

    let off = target - s.omega;
    memory.0 = (memory.0 + off * RATE_I * dt).clamp(Vec3::splat(-MAX_I), Vec3::splat(MAX_I));
    mix(bf, p, p.inertia * (off * RATE_P + memory.0), throttle)
}

/// The throttle of each motor that gives `torque` (N m, body frame) around the stick's thrust.
fn mix(bf: &Betaflight, p: &AircraftParams, torque: Vec3, throttle: f32) -> ActuatorCommands {
    // How much each motor turns the airframe per newton, and all of them together.
    let arms = p.motors.iter().map(|m| {
        let lever = m.pos.cross(m.dir) + m.dir * m.reaction;
        (m, lever)
    });
    let sum = arms.clone().fold(Vec3::splat(1e-12), |a, (_, l)| a + l * l);
    let full = p.motors[0].static_thrust;
    let (least, most) = (full * bf.idle * bf.idle, full * bf.throttle_limit * bf.throttle_limit);
    let room = most - least;
    // Yaw is the weakest axis and asks for the most thrust: it gets what the lean leaves, and
    // never less than a tenth of the room.
    let lean = |l: Vec3| (torque.x / sum.x) * l.x + (torque.z / sum.z) * l.z;
    let turn = |l: Vec3| (torque.y / sum.y) * l.y;
    let peak = |f: &dyn Fn(Vec3) -> f32| arms.clone().map(|(_, l)| f(l).abs()).fold(0.0f32, f32::max);
    let half = 0.5 * room;
    let (lean_peak, turn_peak) = (peak(&lean), peak(&turn));
    let lean_scale = (0.9 * half / lean_peak.max(1e-9)).min(1.0);
    let turn_scale = ((half - lean_peak * lean_scale) / turn_peak.max(1e-9)).min(1.0);
    let part = |l: Vec3| lean(l) * lean_scale + turn(l) * turn_scale;
    let (low, high) = arms.clone().fold((0.0f32, 0.0f32), |(a, b), (_, l)| (a.min(part(l)), b.max(part(l))));
    let power = bf.idle + (bf.throttle_limit - bf.idle) * throttle;
    let base = (full * power * power).clamp(least - low, most - high);
    let mut c = ActuatorCommands::default();
    for (m, l) in arms {
        c.out[m.channel] = ((base + part(l)).max(0.0) / m.static_thrust).sqrt().clamp(0.0, 1.0);
    }
    c
}

/// Turtle mode, for a whoop on its back: the motors on the side that the roll and pitch stick
/// points to turn backwards, as hard as the stick is far out. The other motors stand still, and the
/// throttle does nothing. It turns about one axis, the one the stick is further out on. As with
/// Betaflight's `crashflip_rate`, the motors ease off as the whoop turns faster, and stop when it is
/// over: it does not go on round.
pub fn turn_over(p: &AircraftParams, s: &FlightState, sticks: &Sticks) -> ActuatorCommands {
    let (roll, pitch) = (sticks.roll.clamp(-1.0, 1.0), sticks.pitch.clamp(-1.0, 1.0));
    let push = roll.abs().max(pitch.abs());
    let mut c = ActuatorCommands::default();
    if push < TURTLE_DEADBAND || (s.rot * Vec3::Y).y > 0.0 {
        return c;
    }
    let push = push * (1.0 - s.omega.length() / TURTLE_RATE).max(0.0);
    // Stick right turns the right side down, as in flight, and the right motors, turning backwards,
    // pull that way.
    let turn = if roll.abs() >= pitch.abs() { Vec3::NEG_Z * roll } else { Vec3::X * pitch };
    for m in &p.motors {
        if turn.dot(-m.pos.cross(m.dir)) > 0.0 {
            c.out[m.channel] = -push;
        }
    }
    c
}

/// The stick does nothing this near its middle, and turning this fast (rad/s) the whoop gets no more
/// push.
const TURTLE_DEADBAND: f32 = 0.15;
const TURTLE_RATE: f32 = 10.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// The stock ranges: the lower end is in the range, and the upper end is not.
    #[test]
    fn the_switches_have_the_stock_ranges() {
        assert_eq!([1000, 1500, 1699, 1700, 2000, 2099].map(arm_switch), [false, false, false, true, true, true]);
        assert_eq!([1000, 1500, 1699, 1700, 2000, 2099].map(beeper), [false, false, false, true, true, true]);
        use FlightMode::{Acro, Angle, Horizon};
        assert_eq!([988, 1000, 1299].map(mode), [Angle; 3]);
        assert_eq!([1300, 1500, 1699].map(mode), [Horizon; 3]);
        assert_eq!([1700, 2000, 2012].map(mode), [Acro; 3]);
    }

    /// The whoop goes by the radio's switches while there is a radio: it arms, takes the mode of
    /// CH6, and disarms when the radio goes. Without a radio they are the keyboard's.
    #[test]
    fn the_whoop_follows_the_radios_switches() {
        let params = (simulation_aircraft::find("air65").unwrap().params)();
        let mut c = SimCore::new(params, vec![], false, 9002);
        let radio = |c: &mut SimCore, aux: Option<(u16, u16)>, had: bool| {
            let inputs = follow(c, aux.map(|(ch5, ch6)| AuxChannels { ch5, ch6, ch7: 1000, ch8: 1000 }), had);
            inputs.iter().for_each(|i| c.apply(i));
            assert!(follow(c, aux.map(|(ch5, ch6)| AuxChannels { ch5, ch6, ch7: 1000, ch8: 1000 }), had).is_empty());
            (c.domain.armed, c.domain.mode)
        };
        assert_eq!(radio(&mut c, Some((1000, 1000)), false), (false, FlightMode::Angle));
        assert_eq!(radio(&mut c, Some((2000, 1000)), true), (true, FlightMode::Angle));
        assert_eq!(radio(&mut c, Some((2000, 1500)), true), (true, FlightMode::Horizon));
        assert_eq!(radio(&mut c, Some((2000, 2000)), true), (true, FlightMode::Acro));
        assert_eq!(radio(&mut c, None, true), (false, FlightMode::Acro), "the radio is gone");
        c.apply(&Input::ArmSwitch(true));
        assert_eq!(radio(&mut c, None, false), (true, FlightMode::Acro), "armed from the keyboard");
    }
}

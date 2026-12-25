//! The whoop's flight controller: a small ANGLE mode like Betaflight's. The sticks set a lean and
//! a yaw rate; an outer loop turns the lean error into body rates, an inner loop the rate error
//! into angular acceleration, and the mixer that into the thrust of each motor. As with
//! Betaflight's air mode, the motors keep the whoop level at any throttle: when a motor has no
//! more to give, the others make room.

use crate::sim::Sticks;
use bevy::math::{Quat, Vec3};
use simulation_aircraft::{ActuatorCommands, AircraftParams, Betaflight};
use simulation_physics::FlightState;

/// Rate asked for per lean error (1/s), and its limit (rad/s).
const LEVEL: f32 = 9.0;
const MAX_RATE: f32 = 12.0;
/// Angular acceleration per rate error (1/s), and per its integral (1/s²), with the integral's limit (rad/s²).
const RATE_P: f32 = 28.0;
const RATE_I: f32 = 60.0;
const MAX_I: f32 = 40.0;
/// The throttle is closed below this: on the ground the motors stop.
const CLOSED: f32 = 0.03;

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

/// One step of ANGLE: `rate` scales the sticks (the sim's high and low rates).
pub fn angle_mode(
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
        return ActuatorCommands::default();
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
    let y = sticks.yaw.clamp(-1.0, 1.0);
    let yaw = (y * bf.yaw_centre + y * y.abs() * (bf.yaw_max - bf.yaw_centre)) * rate;
    target += s.rot.inverse() * Vec3::Y * -yaw;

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

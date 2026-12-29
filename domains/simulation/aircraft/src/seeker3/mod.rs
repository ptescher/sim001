//! The DeepSpace Seeker 3: a 3 inch, deadcat quadcopter. A 139 mm wheelbase, four 1505 4000KV
//! motors on 3 inch tri-blade props, 4S, and a flight controller (an F722); 175 g without the
//! pack. It has no wing: ArduPilot flies it as a quadplane with a quad frame
//! (`ardupilot/seeker3.parm`), with a pack that lasts a game of Towers ([`params`]). As it is sold,
//! on Betaflight, it is [`betaflight_params`].
//!
//! The retailer gives the weight, wheelbase, motors and props; the arm layout (the front arms
//! shortened so the props stay out of the camera) and everything about the motors' thrust is an
//! estimate.
//!
//! Outputs (SERVO1 to SERVO4): Motor 1 (front right), Motor 2 (rear left), Motor 3 (front left),
//! Motor 4 (rear right), as ArduPilot's quad X has them.

use crate::{AircraftParams, Betaflight, ContactPoint, MotorSpec, Output, OutputKind, StartStyle};
use glam::Vec3;
use std::f32::consts::PI;

/// Half the width between the motors across the frame (m): 139 mm diagonal.
pub const ARM_X: f32 = 0.049;
/// Where the front and the rear motors are from the CG (m, -Z is forward). The real front arms are
/// shorter than the rear ones (a deadcat: the props stay out of the camera), but the CG is under
/// the middle of the four motors: ArduPilot's mixer takes equal thrust at the four for a level
/// hover, and with the CG anywhere else the quad has to lean against a steady pitch torque.
pub const FRONT_Z: f32 = -0.049;
pub const REAR_Z: f32 = 0.049;
pub const MOTOR_Y: f32 = 0.012;
pub const PROP_RADIUS: f32 = 0.0381;

/// (x, z, channel, the prop turns counter-clockwise from above, as ArduPilot's quad X has it)
pub const LAYOUT: [(f32, f32, usize, bool); 4] =
    [(ARM_X, FRONT_Z, 0, true), (-ARM_X, REAR_Z, 1, true), (-ARM_X, FRONT_Z, 2, false), (ARM_X, REAR_Z, 3, false)];

pub fn params() -> AircraftParams {
    let layout = LAYOUT;
    let motors = layout
        .iter()
        .map(|&(x, z, channel, ccw)| MotorSpec {
            pos: Vec3::new(x, MOTOR_Y, z),
            dir: Vec3::Y,
            // 1505 4000KV on 4S with 3 inch tri-blades: about 430 g static each.
            static_thrust: 4.2,
            // 4000 KV * 15.2 V * ~0.75 loaded * 3 in pitch.
            pitch_speed: 58.0,
            max_current: 20.0,
            spool_tau: 0.03,
            disk_area: PI * PROP_RADIUS * PROP_RADIUS,
            channel,
            forward: false,
            tilt: None,
            lift: true,
            // A counter-clockwise prop (right-hand about up) pushes the airframe round clockwise.
            reaction: if ccw { -0.008 } else { 0.008 },
            rotor_inertia: 0.0,
            tip_speed: 180.0,
            // 4000 KV * 15.2 V * ~0.75 loaded.
            full_rps: 760.0,
            blades: 3,
        })
        .collect();
    // Feet under the motors: it sits level on a pad.
    let contacts =
        layout.iter().map(|&(x, z, _, _)| ContactPoint { pos: Vec3::new(x, -0.022, z), prop: None }).collect();
    AircraftParams {
        // 175 g and a 4S pack: 2500 mAh, so that it flies a game of Towers (8 min) on one charge.
        mass: 0.28,
        inertia: Vec3::new(0.00040, 0.00070, 0.00045),
        surfaces: vec![],
        motors,
        outputs: vec![Output { kind: OutputKind::Motor, invert: false }; 4],
        // Flow along the body's X (side), Y (from above) and Z (head on).
        fuselage_cda: Vec3::new(0.005, 0.012, 0.003),
        spin_damping: Vec3::new(0.0004, 0.0006, 0.0002),
        contacts,
        contact_stiffness: 2500.0,
        contact_damping: 45.0,
        survives: None,
        servo_rate: 600.0 * crate::t1s_ranger::geom::DEG,
        battery_cells: 4.0,
        battery_hv: false,
        battery_capacity_mah: 2500.0,
        battery_resistance: 0.04,
        start: StartStyle::Ground { rest_height: 0.022 },
        flight_controller: true,
        whoop: false,
        betaflight: None,
        // The mode channel: climb-rate hover, position hold, guided, auto, the way home, land.
        rc_modes: vec!["QHOVER", "QLOITER", "GUIDED", "AUTO", "QRTL", "QLAND"],
    }
}

/// The same drone as it is sold: on Betaflight, with the pack that a pilot straps on.
///
/// From Oscar Liang's review: 178 g with a DJI O4 Pro and no pack, 6 to 7 A in a cruise, about 7
/// minutes of that or 4 to 5 of freestyle on a 4S 850 mAh LiPo, and about 150 km/h. BETAFPV's pack
/// of that size weighs 98 to 102 g. Nobody publishes a load chart of the Aether 1505 4000KV: the
/// motor here is a little weaker than the bigger T-Motor F1507 3800KV on a 3 inch tri-blade
/// (550 g at 16.4 A and 15.2 V, and the same shape: thrust with the square of the speed, current
/// with its power of 2.5). The drag is set so that it flies as fast and as long as the review says.
pub fn betaflight_params() -> AircraftParams {
    let mut p = params();
    p.mass = 0.278;
    // The motors and props at the ends of the arms (56 g), the pack over the middle (100 g), and
    // the frame, the stack and the camera along it.
    p.inertia = Vec3::new(0.00034, 0.00046, 0.00023);
    for (m, &(.., ardupilot, ccw)) in p.motors.iter_mut().zip(&LAYOUT) {
        // ArduPilot's motors 1 to 4 are Betaflight's 2, 3, 4 and 1.
        m.channel = [1, 2, 3, 0][ardupilot];
        // The factory has the props turn out at the front (`yaw_motors_reversed = ON`), the other
        // way round from ArduPilot's quad X.
        m.reaction = if ccw { 0.0075 } else { -0.0075 };
        // On a full pack at rest. The pack sags under the four of them: about 440 g each.
        m.static_thrust = 5.6;
        // 4000 KV * 16.8 V * ~0.75 loaded.
        m.full_rps = 840.0;
        m.max_current = 14.0;
        // A 6 g bell 14 mm across, and a 1.6 g prop: an estimate from their sizes.
        m.rotor_inertia = 8.0e-7;
    }
    // It lies on its pack when it is upside down, and the tips of the props are not guarded.
    for (x, z) in [(0.015, 0.035), (0.015, -0.025), (-0.015, 0.035), (-0.015, -0.025)] {
        p.contacts.push(ContactPoint { pos: Vec3::new(x, 0.037, z), prop: None });
    }
    for (i, &(x, z, ..)) in LAYOUT.iter().enumerate() {
        let out = Vec3::new(x, 0.0, z).normalize() * PROP_RADIUS;
        p.contacts.push(ContactPoint { pos: Vec3::new(x, MOTOR_Y, z) + out, prop: Some(i) });
    }
    p.fuselage_cda = Vec3::new(0.005, 0.0085, 0.003);
    // Softer feet than the ArduPilot one's: it is easier to turn, and would shake itself over.
    (p.contact_stiffness, p.contact_damping) = (2000.0, 11.0);
    // A carbon frame on grass: an estimate.
    p.survives = Some(12.0);
    p.battery_capacity_mah = 850.0;
    p.battery_resistance = 0.035;
    p.flight_controller = false;
    p.rc_modes = vec![];
    p.betaflight = Some(Betaflight {
        name: "seeker3",
        angle_limit: 60f32.to_radians(),
        rate_centre: 70f32.to_radians(),
        // The factory's `roll_srate = 62`.
        rate_max: 620f32.to_radians(),
        idle: 0.055,
        throttle_limit: 1.0,
    });
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ArduPilot's quad X yaws the nose right by speeding up the counter-clockwise motors (1 and 2),
    /// whose reaction turns the airframe clockwise from above: about -Y.
    #[test]
    fn the_counter_clockwise_motors_turn_the_airframe_clockwise() {
        let p = params();
        let yaw = |channel: usize| p.motors.iter().find(|m| m.channel == channel).unwrap().reaction;
        assert!(yaw(0) < 0.0 && yaw(1) < 0.0, "motors 1 and 2 turn counter-clockwise");
        assert!(yaw(2) > 0.0 && yaw(3) > 0.0, "motors 3 and 4 turn clockwise");
        assert_eq!(yaw(0) + yaw(2), 0.0, "level thrust leaves no steady yaw torque");
    }

    /// On Betaflight it is the drone as it is sold: 178 g, a 4S 850 mAh pack of 100 g, and the
    /// motors in Betaflight's order with the props turning out at the front (the factory's
    /// `yaw_motors_reversed = ON`).
    #[test]
    fn on_betaflight_it_is_the_drone_as_sold() {
        let p = betaflight_params();
        assert_eq!((p.mass, p.battery_cells, p.battery_hv, p.battery_capacity_mah), (0.278, 4.0, false, 850.0));
        assert!(p.betaflight.is_some() && !p.flight_controller && !p.whoop && p.rc_modes.is_empty());
        // Betaflight's order: 1 rear right, 2 front right, 3 rear left, 4 front left.
        for (channel, right, rear, ccw) in
            [(0, true, true, true), (1, true, false, false), (2, false, true, false), (3, false, false, true)]
        {
            let m = p.motors.iter().find(|m| m.channel == channel).unwrap();
            assert_eq!((m.pos.x > 0.0, m.pos.z > 0.0, m.reaction < 0.0), (right, rear, ccw), "motor {}", channel + 1);
        }
        // The one that ArduPilot flies in Towers keeps its big pack.
        assert_eq!((params().battery_capacity_mah, params().mass), (2500.0, 0.28));
    }
}

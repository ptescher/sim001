//! The BETAFPV Air65 II: a 65 mm, one-cell, brushless tiny whoop with ducted 31 mm props, on an
//! ExpressLRS receiver and a Betaflight flight controller. The sim flies it with a small
//! Betaflight of its own (the root crate's `betaflight`), so it needs no ArduPilot.
//!
//! BETAFPV gives the wheelbase, the 0702 motors and the 31 mm props, and up to about 28 to 37 g of
//! thrust a motor, depending on its KV and prop. Its load chart gives the current: 4.19 A at 32 g
//! for the 0702SE II 23000KV. The inertia, the drag and the prop's torque are estimates.
//!
//! Outputs, in Betaflight's motor order: 1 rear right, 2 front right, 3 rear left, 4 front left.

use crate::{AircraftParams, Betaflight, ContactPoint, MotorSpec, Output, OutputKind, StartStyle};
use glam::Vec3;
use std::f32::consts::PI;

/// Take-off weight with a 300 mAh 1S pack (kg).
pub const MASS: f32 = 0.025;
/// Half the distance between neighbouring motors (m): 65 mm on the diagonal.
pub const ARM: f32 = 0.023;
pub const MOTOR_Y: f32 = 0.004;
pub const PROP_RADIUS: f32 = 0.0155;
/// The outside of a duct, from its motor (m).
pub const DUCT_RADIUS: f32 = PROP_RADIUS + 0.0022;
/// The bottom of the ducts and the battery, and the top of the canopy, from the CG (m).
pub const BOTTOM: f32 = -0.012;
pub const TOP: f32 = 0.022;
/// The ducts' upper rims (m).
const RIM: f32 = 0.0055;

/// (x, z, channel, the prop turns counter-clockwise from above): the props turn in at the front.
pub const LAYOUT: [(f32, f32, usize, bool); 4] =
    [(ARM, ARM, 0, false), (ARM, -ARM, 1, true), (-ARM, ARM, 2, true), (-ARM, -ARM, 3, false)];

pub fn params() -> AircraftParams {
    let motors = LAYOUT
        .iter()
        .map(|&(x, z, channel, ccw)| MotorSpec {
            pos: Vec3::new(x, MOTOR_Y, z),
            dir: Vec3::Y,
            // 32 g.
            static_thrust: 0.314,
            pitch_speed: 30.0,
            max_current: 4.19,
            spool_tau: 0.02,
            disk_area: PI * PROP_RADIUS * PROP_RADIUS,
            channel,
            forward: false,
            tilt: None,
            lift: true,
            reaction: if ccw { -0.0035 } else { 0.0035 },
            // A 0.7 g bell 7 mm across, and a 0.2 g prop: an estimate from their sizes.
            rotor_inertia: 2.0e-8,
            tip_speed: 88.0,
            // An estimate: what the prop needs for this thrust with a thrust coefficient of 0.18,
            // and about 27000 KV * 4 V * 0.7 loaded.
            full_rps: 1240.0,
            // Gemfan 1219S or 1207, by the version.
            blades: 3,
        })
        .collect();
    // It rests on the ducts, and lies on its canopy and their upper rims when it is upside down. The
    // ducts guard the props, so touching the ground is no prop strike.
    let corner = ARM + DUCT_RADIUS;
    let contacts = [(BOTTOM, corner), (RIM, corner), (TOP, 0.5 * ARM)]
        .into_iter()
        .flat_map(|(y, r)| [(r, r), (r, -r), (-r, r), (-r, -r)].map(|(x, z)| Vec3::new(x, y, z)))
        .map(|pos| ContactPoint { pos, prop: None })
        .collect();
    AircraftParams {
        mass: MASS,
        inertia: Vec3::new(1.0e-5, 1.5e-5, 7.5e-6),
        surfaces: vec![],
        motors,
        outputs: vec![Output { kind: OutputKind::Motor, invert: false }; 4],
        // The ducts catch the air: it does about 12 m/s leaned over at 60 degrees.
        fuselage_cda: Vec3::new(0.004, 0.005, 0.004),
        spin_damping: Vec3::new(1.0e-6, 1.5e-6, 1.0e-6),
        contacts,
        contact_stiffness: 100.0,
        contact_damping: 0.75,
        // Light, with guards round the props: an estimate. It falls at 9 m/s, and flies at 12.
        survives: Some(15.0),
        servo_rate: 0.0,
        battery_cells: 1.0,
        battery_hv: true,
        battery_capacity_mah: 300.0,
        battery_resistance: 0.03,
        start: StartStyle::Ground { rest_height: -BOTTOM },
        flight_controller: false,
        whoop: true,
        betaflight: Some(Betaflight {
            name: "air65",
            angle_limit: 60f32.to_radians(),
            rate_centre: 70f32.to_radians(),
            rate_max: 670f32.to_radians(),
            idle: 0.055,
            throttle_limit: 1.0,
        }),
        rc_modes: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_light_quad_with_power_to_spare() {
        let p = params();
        assert_eq!((p.motors.len(), p.surfaces.len(), p.battery_cells), (4, 0, 1.0));
        assert_eq!(p.mass, 0.025, "25 g with the battery");
        let thrust: f32 = p.motors.iter().map(|m| m.static_thrust).sum();
        assert!((4.0..8.0).contains(&(thrust / (p.mass * 9.81))));
        assert_eq!(p.motors.iter().map(|m| m.reaction).sum::<f32>(), 0.0, "level thrust leaves no yaw torque");
        assert_eq!(p.betaflight.unwrap().throttle_limit, 1.0, "the throttle is not limited");
    }
}

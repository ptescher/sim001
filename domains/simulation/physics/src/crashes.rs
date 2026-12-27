//! What a hit does: a small quadcopter tumbles and can fly on, and a plane is wrecked.

use super::*;
use simulation_aircraft::t1s_ranger;

/// A quadcopter on Betaflight `up` m over flat ground, with the motors off, moving at `vel`.
fn falling(p: &AircraftParams, up: f32, vel: Vec3) -> FlightState {
    let mut s = FlightState::new(p, &Start { pos: Vec3::ZERO, heading: 0.0 });
    (s.phase, s.pos, s.vel) = (Phase::Flying, Vec3::Y * up, vel);
    s
}

fn quads() -> [AircraftParams; 2] {
    [simulation_aircraft::air65::params(), simulation_aircraft::seeker3::betaflight_params()]
}

fn coast(p: &AircraftParams, s: &mut FlightState, ground: &dyn Terrain, o: &[Obstacle], secs: f32) {
    for _ in 0..(secs * 1000.0) as u32 {
        step(p, s, &ActuatorCommands::default(), &Environment::default(), ground, o, 0.001);
    }
}

/// Thrown at the ground at 10 m/s, at any lean, a small quadcopter tumbles and comes to rest. A
/// harder hit breaks it, and so does a lesser one a plane.
#[test]
fn a_small_quad_survives_a_crash() {
    for p in quads() {
        for lean in [0.0, 0.7, 1.6, 2.5, PI] {
            let mut s = falling(&p, 1.0, Vec3::new(4.0, -9.0, 0.0));
            s.rot = Quat::from_rotation_z(lean) * Quat::from_rotation_x(0.3);
            coast(&p, &mut s, &Flat, &[], 6.0);
            assert_eq!(s.phase, Phase::Flying, "lean {lean}: {}", s.crash_reason);
            assert!(s.on_ground && s.vel.length() < 0.1 && s.omega.length() < 0.5, "lean {lean}: {}", s.vel);
            assert!((-0.02..0.15).contains(&s.pos.y), "lean {lean}: {} m up", s.pos.y);
        }
        let mut s = falling(&p, 1.0, Vec3::Y * -17.0);
        coast(&p, &mut s, &Flat, &[], 1.0);
        assert!(s.crash_reason.starts_with("Hard impact"), "{:?}", s.phase);
    }
    let p = t1s_ranger::params();
    let mut s = falling(&p, 1.0, Vec3::Y * -7.0);
    coast(&p, &mut s, &Flat, &[], 1.0);
    assert_eq!(s.phase, Phase::Crashed);
}

struct Lake;
impl Terrain for Lake {
    fn height(&self, _: f32, _: f32) -> f32 {
        0.0
    }
    fn normal(&self, _: f32, _: f32) -> Vec3 {
        Vec3::Y
    }
    fn is_runway(&self, _: f32, _: f32) -> bool {
        false
    }
    fn is_water(&self, _: f32, _: f32) -> bool {
        true
    }
}

#[test]
fn water_ends_the_flight_of_a_small_quad_too() {
    for p in quads() {
        let mut s = falling(&p, 0.3, Vec3::ZERO);
        coast(&p, &mut s, &Lake, &[], 1.0);
        assert!(s.crash_reason.starts_with("Splashdown"), "{:?}", s.phase);
    }
}

/// It bounces off a wall and never gets into the building; it can lie on the roof.
#[test]
fn a_small_quad_bounces_off_a_building() {
    let house = Obstacle { pos: Vec3::Y * 3.0, radius: 5.0, top: 6.0, bottom: -3.0, shape: Shape::Solid };
    for p in quads() {
        let mut s = falling(&p, 3.0, Vec3::X * -9.0);
        s.pos.x = 7.0;
        for _ in 0..800 {
            coast(&p, &mut s, &Flat, &[house], 0.001);
            assert!(s.pos.x > 4.6, "{:.2} m into the wall", 5.0 - s.pos.x);
        }
        assert!(s.phase == Phase::Flying && s.vel.x > 0.3, "it comes back: {} {}", s.vel, s.crash_reason);
        let mut s = falling(&p, 8.0, Vec3::ZERO);
        coast(&p, &mut s, &Flat, &[house], 5.0);
        assert!(s.phase == Phase::Flying && s.on_ground, "{}", s.crash_reason);
        assert!((5.99..6.1).contains(&s.pos.y) && s.vel.length() < 0.05, "on the roof: {}", s.pos.y);
    }
    let p = t1s_ranger::params();
    let mut s = falling(&p, 3.0, Vec3::X * -9.0);
    s.pos.x = 7.0;
    coast(&p, &mut s, &Flat, &[house], 0.5);
    assert_eq!(s.crash_reason, "Hit an obstacle");
}

/// A command below 0 turns a motor of a small quadcopter backwards: its prop stops first, and
/// then pushes the other way, with less than it has forwards.
#[test]
fn a_motor_turned_backwards_pushes_the_other_way() {
    for p in quads() {
        let mut s = falling(&p, 50.0, Vec3::ZERO);
        let run = |s: &mut FlightState, to: f32, secs: f32| {
            let mut cmd = ActuatorCommands::default();
            cmd.out[..4].fill(to);
            for _ in 0..(secs * 1000.0) as u32 {
                step(&p, s, &cmd, &Environment::default(), &Flat, &[], 0.001);
            }
            (s.thrust.iter().sum::<f32>(), s.voltage)
        };
        let (ahead, _) = run(&mut s, 0.6, 0.2);
        assert!(ahead > 0.0);
        assert!(run(&mut s, -0.6, 0.01).0 >= 0.0, "it runs down first");
        let (back, volts) = run(&mut s, -0.6, 0.3);
        assert!((0.3..0.8).contains(&(-back / ahead)), "{back} N against {ahead} N");
        assert!(volts.is_finite() && s.spool.iter().all(|f| *f > 0.0), "{volts} V");
    }
}

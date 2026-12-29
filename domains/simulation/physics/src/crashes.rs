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
    let o = Obstacles::new(o.to_vec());
    for _ in 0..(secs * 1000.0) as u32 {
        step(p, s, &ActuatorCommands::default(), &Environment::default(), ground, &o, 0.001);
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

/// A box round `at`, 6 m high, `half` its sides, turned by `yaw`.
fn block(at: Vec3, half: Vec2, yaw: f32) -> Obstacle {
    let shape = Shape::Block { half, yaw };
    Obstacle { pos: at + Vec3::Y * 3.0, radius: half.length(), top: 6.0, bottom: -3.0, shape }
}

/// A long building is its box: the air beside it is free, its wall is where it is drawn, whichever
/// way it is turned, and it can be lain on up to its corners.
#[test]
fn a_small_quad_bounces_off_the_walls_of_a_long_building() {
    for (p, yaw) in quads().into_iter().flat_map(|p| [0.0, 0.6, -2.0].map(|yaw| (p.clone(), yaw))) {
        let turn = Quat::from_rotation_y(yaw);
        let house = block(Vec3::ZERO, Vec2::new(5.0, 30.0), yaw);
        // At its long wall, and at its end.
        for (from, way, wall) in
            [(Vec3::new(7.0, 3.0, 12.0), Vec3::X, 5.0), (Vec3::new(-3.0, 3.0, 32.0), Vec3::Z, 30.0)]
        {
            let mut s = falling(&p, 0.0, turn * way * -9.0);
            s.pos = turn * from;
            for _ in 0..800 {
                let free = (turn.inverse() * s.pos).dot(way) > wall + 1.0;
                let before = s.vel;
                coast(&p, &mut s, &Flat, &[house], 0.001);
                let out = (turn.inverse() * s.pos).dot(way) - wall;
                assert!(out > -0.4, "{:.2} m into the wall", -out);
                assert!(!free || (s.vel - before).length() < 0.1, "nothing to hit {out:.1} m from the wall");
            }
            let back = (turn.inverse() * s.vel).dot(way);
            assert!(s.phase == Phase::Flying && back > 0.3, "it comes back: {back} {}", s.crash_reason);
        }
        let mut s = falling(&p, 0.0, Vec3::ZERO);
        s.pos = turn * Vec3::new(4.0, 8.0, 29.0);
        coast(&p, &mut s, &Flat, &[house], 5.0);
        assert!(s.phase == Phase::Flying && s.on_ground, "{}", s.crash_reason);
        assert!((5.99..6.1).contains(&s.pos.y) && s.vel.length() < 0.05, "on the roof: {}", s.pos);
        // Beside it, it falls to the ground.
        let mut s = falling(&p, 0.0, Vec3::ZERO);
        s.pos = turn * Vec3::new(9.0, 8.0, 0.0);
        coast(&p, &mut s, &Flat, &[house], 5.0);
        assert!(s.pos.y < 0.2, "on the ground: {}", s.pos);
    }
}

/// A building of several boxes has one roof: over the seam between two, it lies as it does elsewhere.
#[test]
fn a_small_quad_lies_over_the_seam_of_two_boxes() {
    for p in quads() {
        let half = Vec2::new(5.0, 5.0);
        let boxes = [block(Vec3::X * -5.0, half, 0.0), block(Vec3::X * 5.0, half, 0.0)];
        for (x, lean) in [-0.03, -0.01, 0.0, 0.01, 0.03].into_iter().flat_map(|x| [(x, 0.0), (x, PI)]) {
            let mut s = falling(&p, 6.3, Vec3::ZERO);
            s.pos.x = x;
            s.rot = Quat::from_rotation_z(lean);
            let mut alone = s.clone();
            coast(&p, &mut s, &Flat, &boxes, 4.0);
            coast(&p, &mut alone, &Flat, &[block(Vec3::ZERO, half, 0.0)], 4.0);
            assert_eq!(s.phase, Phase::Flying, "{}", s.crash_reason);
            assert!(s.pos.distance(alone.pos) < 0.02, "x {x}, lean {lean}: {} against {}", s.pos, alone.pos);
        }
    }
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
                step(&p, s, &cmd, &Environment::default(), &Flat, &Obstacles::NONE, 0.001);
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

/// A box from `lo` to `hi` up, `half` its sides: what a room is made of.
fn slab(at: Vec2, half: Vec2, lo: f32, hi: f32) -> Obstacle {
    let pos = Vec3::new(at.x, 0.5 * (lo + hi), at.y);
    Obstacle { pos, radius: half.length(), top: hi, bottom: lo, shape: Shape::Block { half, yaw: 0.0 } }
}

/// A room's walls are thin: at any speed a small quadcopter survives, it comes back into the room, and does
/// not go through to the next one.
#[test]
fn a_small_quad_does_not_go_through_a_thin_wall() {
    let wall = slab(Vec2::X * 2.0, Vec2::new(0.07, 3.0), 0.0, 2.6);
    for p in quads() {
        for speed in [0.5, 3.0, 8.0, p.survives.unwrap() - 0.5] {
            let mut s = falling(&p, 1.5, Vec3::X * speed);
            s.pos.x = 1.85;
            for _ in 0..300 {
                coast(&p, &mut s, &Flat, &[wall], 0.001);
                assert!(s.pos.x < 2.0, "{speed} m/s: through the wall, at {}", s.pos);
            }
            assert!(s.phase == Phase::Flying && s.vel.x < 0.0, "{speed} m/s: {} {}", s.vel, s.crash_reason);
        }
    }
}

/// A ceiling pushes it down: it neither goes through to the floor above, nor is lifted onto it.
#[test]
fn a_ceiling_stops_a_small_quad() {
    let floor_above = slab(Vec2::ZERO, Vec2::splat(4.0), 2.6, 2.8);
    for p in quads() {
        for speed in [2.0, 6.0, p.survives.unwrap() - 0.5] {
            let mut s = falling(&p, 2.2, Vec3::Y * speed);
            let mut highest = 0.0f32;
            for _ in 0..1500 {
                coast(&p, &mut s, &Flat, &[floor_above], 0.001);
                highest = highest.max(s.pos.y);
            }
            assert!(highest < 2.7, "{speed} m/s: {highest} m up, in the ceiling");
            assert!(s.phase == Phase::Flying && s.pos.y < 1.0, "{speed} m/s: it falls back: {}", s.pos);
        }
        let mut s = falling(&p, 2.2, Vec3::Y * (p.survives.unwrap() + 2.0));
        coast(&p, &mut s, &Flat, &[floor_above], 0.2);
        assert!(s.crash_reason.starts_with("Hit an obstacle"), "{:?} {}", s.phase, s.pos);
    }
}

/// It can lie on a table and fly under it: just under the top, the table does not lift it onto it.
#[test]
fn a_small_quad_flies_under_a_table_and_lies_on_it() {
    let table = slab(Vec2::ZERO, Vec2::new(1.0, 0.5), 0.70, 0.76);
    for p in quads() {
        let mut s = falling(&p, 0.55, Vec3::ZERO);
        coast(&p, &mut s, &Flat, &[table], 0.05);
        assert!(s.pos.y < 0.55 && s.vel.y < 0.0, "under it, it falls: {} {}", s.pos, s.vel);
        for drop in [0.9, 2.0] {
            let mut s = falling(&p, drop, Vec3::ZERO);
            coast(&p, &mut s, &Flat, &[table], 4.0);
            assert!(s.phase == Phase::Flying && s.on_ground, "from {drop} m: {}", s.crash_reason);
            assert!((0.75..0.86).contains(&s.pos.y), "from {drop} m it lies on the table: {}", s.pos);
        }
    }
}

/// Of two surfaces under it, a whoop lies on the upper one: the cushion, not the bench below it.
#[test]
fn a_small_quad_lies_on_the_upper_of_two_boxes() {
    let bench = slab(Vec2::ZERO, Vec2::splat(1.0), -0.5, 0.4);
    let cushion = slab(Vec2::ZERO, Vec2::splat(0.5), 0.4, 0.8);
    for p in quads() {
        for boxes in [[bench, cushion], [cushion, bench]] {
            let mut s = falling(&p, 1.1, Vec3::ZERO);
            coast(&p, &mut s, &Flat, &boxes, 3.0);
            assert!(s.phase == Phase::Flying && s.pos.y > 0.79, "{} {}", s.pos, s.crash_reason);
        }
    }
}

/// However hard it lands, what is to be seen of a small quadcopter stays out of the ground.
#[test]
fn a_hard_landing_does_not_push_a_small_quad_into_the_ground() {
    for p in quads() {
        for (lean, down) in [(0.0, 4.0), (0.0, 9.0), (0.7, 6.0), (2.6, 9.0)] {
            let mut s = falling(&p, 0.3, Vec3::Y * -down);
            s.rot = Quat::from_rotation_z(lean);
            for _ in 0..1500 {
                coast(&p, &mut s, &Flat, &[], 0.001);
                let low = p.contacts.iter().map(|c| (s.pos + s.rot * c.pos).y).fold(f32::MAX, f32::min);
                assert!(low > -GIVE - 0.0005, "lean {lean}, {down} m/s: {low}");
            }
        }
    }
}

//! The scene `clubhouse`: the pilot and the whoop are indoors, in winter. The scene is chosen once in a
//! process, so this is a test file of its own.

use glam::Vec3;
use simulation_physics::{Environment, FlightState, Obstacles, Phase, step};
use visualization_world::terrain::{self, WorldTerrain};
use visualization_world::{clubhouse, environment};

fn scene() -> clubhouse::Clubhouse {
    let _ = environment::set_environment(environment::Environment::named("clubhouse").unwrap());
    let c = clubhouse::clubhouse().unwrap();
    clubhouse::Clubhouse { origin: c.origin, parts: c.parts.clone(), props: c.props.clone(), lamps: c.lamps.clone() }
}

#[test]
fn the_pilot_starts_indoors_and_home_stays_at_the_pilot_box() {
    scene();
    assert_eq!(terrain::site_title(), "Alpine Clubhouse");
    assert!(environment::winter());
    assert!(clubhouse::indoors(terrain::pilot_stand().pos + Vec3::Y));
    assert_eq!(terrain::start().pos, terrain::pilot_stand().pos);
    assert!(!clubhouse::indoors(terrain::pilot_pos()));
}

/// Thrown about the great room with its motors off, in many directions, a whoop bounces off what is there
/// and comes to rest: it is always in the clubhouse, or out through the open door.
#[test]
fn a_whoop_does_not_leave_through_the_walls() {
    let c = scene();
    let p = simulation_aircraft::air65::params();
    let obstacles = Obstacles::new(terrain::obstacles(&[], &terrain::buildings()));
    let from =
        [Vec3::new(-2.6, 2.2, 2.4), Vec3::new(4.0, 1.6, -1.2), Vec3::new(5.0, 1.6, 3.0), Vec3::new(4.0, 4.2, -1.4)];
    for (i, at) in from.into_iter().enumerate() {
        for k in 0..24 {
            let turn = k as f32 * 0.7 + i as f32;
            let way = Vec3::new(turn.cos(), [-0.4, 0.2, 0.9][k % 3], turn.sin()).normalize();
            let mut s = FlightState::new(&p, &terrain::start());
            (s.phase, s.pos, s.vel) = (Phase::Flying, c.origin + at, way * [4.0, 9.0, 14.0][k % 3]);
            for _ in 0..2400 {
                step(
                    &p,
                    &mut s,
                    &Default::default(),
                    &Environment { wind: Vec3::ZERO },
                    &WorldTerrain,
                    &obstacles,
                    1.0 / 1200.0,
                );
                let l = s.pos - c.origin;
                let out_of_the_door = l.z < -5.6 && (-5.3..-2.7).contains(&l.x);
                if out_of_the_door {
                    break;
                }
                // (It can push a few centimetres into a wall before that throws it back, and not into the floor.)
                let inside = l.x.abs() < 8.8 && l.z.abs() < 5.8 && (0.0..5.3).contains(&l.y);
                assert!(inside, "from {at} along {way}: at {l}");
                assert_eq!(s.phase, Phase::Flying, "from {at} along {way}: {} at {l}", s.crash_reason);
            }
        }
    }
}

/// The top of what is drawn under `at` (in the clubhouse's frame), of all that is wide enough to lie on.
fn drawn_under(c: &clubhouse::Clubhouse, at: Vec3) -> f32 {
    let under = |p: &&clubhouse::Part| {
        (p.lo.x..p.hi.x).contains(&at.x) && (p.lo.z..p.hi.z).contains(&at.z) && p.hi.y <= at.y && p.pitch == 0.0
    };
    c.parts.iter().filter(under).map(|p| p.hi.y).fold(f32::MIN, f32::max)
}

/// How low the whoop reaches as it is drawn: its ducts' rims and its battery.
fn lowest(s: &FlightState) -> f32 {
    use simulation_aircraft::air65::{ARM, DUCT_RADIUS};
    let r = DUCT_RADIUS;
    let rims = [(ARM, ARM), (ARM, -ARM), (-ARM, ARM), (-ARM, -ARM)].into_iter().flat_map(|(x, z)| {
        (0..16).flat_map(move |k| {
            let a = k as f32 / 16.0 * std::f32::consts::TAU;
            [-0.0055, 0.0055].map(|y| Vec3::new(x + r * a.cos(), y, z + r * a.sin()))
        })
    });
    let battery = [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)]
        .map(|(x, z)| Vec3::new(0.0055 * x, -0.01075, 0.002 + 0.028 * z));
    rims.chain(battery).map(|p| (s.pos + s.rot * p).y).fold(f32::MAX, f32::min)
}

/// Dropped from `high` over places of every floor, rug and table top, the whoop never goes through what is
/// drawn there, and lies on it in the end.
fn drop_it(high: f32, deepest: f32) {
    let c = scene();
    let p = simulation_aircraft::air65::params();
    let obstacles = Obstacles::new(terrain::obstacles(&[], &terrain::buildings()));
    let spots = [
        ("the start", clubhouse::stand().unwrap().pos - c.origin + Vec3::new(0.0, 0.0, -2.2), 0.0),
        ("the great room's rug", Vec3::new(-4.0, 0.0, 2.2), 0.008),
        ("the boot room's rug", Vec3::new(4.5, 0.0, 2.6), 0.008),
        ("the bare floor", Vec3::new(-2.2, 0.0, 3.9), 0.0),
        ("the bunk room's rug", Vec3::new(5.3, 2.9, -1.8), f32::NAN),
        ("the gallery", Vec3::new(2.1, 2.9, 0.5), f32::NAN),
    ];
    let mut wrong = vec![];
    for (name, at, top) in spots {
        for tilt in [0.0, 0.5, 2.6] {
            let at = Vec3::new(at.x, at.y + 0.3, at.z);
            let floor = drawn_under(&c, at);
            assert!(top.is_nan() || (floor - top).abs() < 0.021, "{name}: {floor}");
            let mut s = FlightState::new(&p, &terrain::start());
            (s.phase, s.pos, s.vel) =
                (Phase::Flying, c.origin + Vec3::new(at.x, floor + high + 0.03, at.z), Vec3::ZERO);
            s.rot = glam::Quat::from_rotation_z(tilt);
            let mut worst = f32::MAX;
            let mut end = 0.0;
            for _ in 0..1800 {
                step(
                    &p,
                    &mut s,
                    &Default::default(),
                    &Environment { wind: Vec3::ZERO },
                    &WorldTerrain,
                    &obstacles,
                    1.0 / 600.0,
                );
                end = lowest(&s) - c.origin.y - floor;
                worst = worst.min(end);
            }
            if worst < -deepest || end.abs() > 0.004 && tilt == 0.0 || end < -0.002 {
                wrong.push(format!(
                    "{name}, turned {tilt}: {:.1} mm deep, lies {:.1} mm over it",
                    -1e3 * worst,
                    1e3 * end
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_whoop_lies_on_what_is_drawn_under_it() {
    drop_it(0.005, 0.002);
}

/// From a table's height, it comes down at 4 m/s.
#[test]
fn a_hard_landing_does_not_push_the_whoop_through_the_floor() {
    // (The physics lets it give 4 mm, and the rest is rounding.)
    drop_it(0.8, 0.0041);
}

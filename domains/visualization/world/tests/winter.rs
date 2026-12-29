//! The Alpine Valley in winter: the first snow an aircraft comes to stops it. The season can be set
//! once in a process, so this is a test file of its own.

use glam::Vec3;
use simulation_physics::{Environment, FlightState, Obstacles, Phase, Start, Terrain, step};
use visualization_world::environment::{self, Season};
use visualization_world::terrain::{self, WATER_LEVEL, WorldTerrain, ground_height};
use visualization_world::{railway, stream, village};

fn winter() {
    let _ = environment::set_environment(environment::Environment::named("winter").unwrap());
    assert_eq!(environment::environment().season, Season::Winter);
}

/// Drops a whoop with its motors off from 1 m over the snow at (x, z), and gives it 3 s.
fn dropped(x: f32, z: f32, from: f32) -> FlightState {
    let p = simulation_aircraft::air65::params();
    let mut s = FlightState::new(&p, &Start { pos: Vec3::new(x, from, z), heading: 0.0 });
    s.phase = Phase::Flying;
    s.pos = Vec3::new(x, from, z);
    let calm = Environment { wind: Vec3::ZERO };
    for _ in 0..3600 {
        step(&p, &mut s, &Default::default(), &calm, &WorldTerrain, &Obstacles::NONE, 1.0 / 1200.0);
    }
    s
}

#[test]
fn a_whoop_lands_on_the_snow_of_the_frozen_lake() {
    winter();
    let c = terrain::lake_center();
    let s = dropped(c.x, c.y, WATER_LEVEL + 1.0);
    assert_eq!(s.phase, Phase::Flying, "{}", s.crash_reason);
    assert!((0.0..0.1).contains(&(s.pos.y - WATER_LEVEL)), "it lies {:.2} m over the snow", s.pos.y - WATER_LEVEL);
    assert!(!WorldTerrain.is_water(c.x, c.y), "the lake is frozen");
}

/// The far mountains are drawn with triangles of 6 m: the snow between their corners is solid too.
#[test]
fn the_snow_of_the_mountains_is_solid_where_it_is_drawn() {
    winter();
    let size = 2.0 * terrain::half_size() / 9.0;
    let cell = size / 96.0;
    let (x0, z0) = (-4.5 * size, -4.5 * size);
    let mut worst = 0f32;
    for j in (0..96).step_by(3) {
        for i in (0..96).step_by(3) {
            let (x, z) = (x0 + i as f32 * cell, z0 + j as f32 * cell);
            // The middle of the edge between a cell's two triangles.
            let drawn = 0.5 * (ground_height(x + cell, z) + ground_height(x, z + cell));
            worst = worst.max((drawn - WorldTerrain.height(x + cell / 2.0, z + cell / 2.0)).abs());
        }
    }
    assert!(worst < 0.02, "the snow is drawn {worst:.2} m off what stops an aircraft");
}

/// Snow that has bridged the stream, the snow over the railway's track and the plough's banks along
/// the streets and the line all stand over the ground.
#[test]
fn the_snow_on_the_stream_the_track_and_the_banks_is_solid() {
    winter();
    let over = |x: f32, z: f32| WorldTerrain.height(x, z) - ground_height(x, z);
    let s = stream::stream().unwrap();
    let bridged = s.nodes.iter().filter(|k| over(k.at.x, k.at.y) > 0.2).count();
    assert!(bridged > 5, "snow bridges the stream at {bridged} of {} points", s.nodes.len());

    let r = railway::railway().unwrap();
    let u = (r.portals[0] + r.portals[1]) / 2.0;
    let us: Vec<f32> = (0..80).map(|k| u - 200.0 + 5.0 * k as f32).collect();
    let track = us
        .iter()
        .filter(|&&u| {
            let p = r.point(u, 0.0);
            over(p.x, p.y) > 0.3
        })
        .count();
    assert!(track > 50, "snow over the track at {track} of 80 points");
    let banks = us
        .iter()
        .filter(|&&u| {
            let p = r.point(u, 2.8);
            over(p.x, p.y) > 0.25
        })
        .count();
    assert!(banks > 30, "a bank beside the track at {banks} of 80 points");

    let v = village::village().unwrap();
    let edge = village::STREET_HALF_WIDTH + 1.4;
    let (mut banked, mut all) = (0, 0);
    for &(a, b) in &v.streets {
        let out = (b - a).normalize_or_zero().perp() * edge;
        for q in [a.lerp(b, 0.5) + out, a.lerp(b, 0.5) - out] {
            all += 1;
            banked += usize::from(over(q.x, q.y) > 0.3);
        }
    }
    assert!(banked * 4 > all, "a bank beside the street at {banked} of {all} points");
}

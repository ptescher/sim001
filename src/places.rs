//! Places in the sky that start a game: fly into one, and its game begins as you fly.
//!
//! They are not things in the world. Nothing can hit them, no camera of the plane or the ground
//! station sees them, and the HUD draws them (see `overlay`).

use crate::terrain;
use bevy::math::{Quat, Vec3};
use recreation_games::Field;
use recreation_tricks::{Craft, Mode};
use simulation_physics::Obstacle;

/// What flying into a place starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Tag,
    Tricks(Mode),
}

impl Start {
    pub fn name(self) -> &'static str {
        match self {
            Start::Tag => "TAG",
            Start::Tricks(mode) => mode.name(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub start: Start,
    pub at: Vec3,
    pub radius: f32,
}

impl Place {
    pub fn holds(&self, p: Vec3) -> bool {
        p.distance_squared(self.at) < self.radius * self.radius
    }
}

/// Each place, and how far to the right of straight ahead it is from the pilot box (degrees). The
/// way straight ahead stays free: planes are thrown there.
const PLACES: [(Start, f32); 4] = [
    (Start::Tag, -28.0),
    (Start::Tricks(Mode::Lessons), 28.0),
    (Start::Tricks(Mode::Calls), 46.0),
    (Start::Tricks(Mode::Freestyle), 64.0),
];

/// The places round the field, over whatever stands there.
pub fn lay_out(field: &Field, craft: Craft, obstacles: &[Obstacle]) -> Vec<Place> {
    let (distance, height, radius) = match craft {
        Craft::Plane => (100.0, 25.0, 7.0),
        Craft::Quad => (35.0, 10.0, 3.0),
        // A whoop stays near, and low.
        Craft::Whoop => (9.0, 2.0, 0.8),
    };
    PLACES
        .iter()
        .map(|&(start, right)| {
            let ahead = Quat::from_rotation_y(field.heading - right.to_radians()) * Vec3::NEG_Z;
            let mut at = field.pilot + ahead * distance;
            at.y = terrain::ground_height(at.x, at.z) + height;
            for o in obstacles {
                let away = Vec3::new(o.pos.x - at.x, 0.0, o.pos.z - at.z).length();
                if away < o.radius + 1.5 * radius {
                    at.y = at.y.max(o.top + 1.5 * radius);
                }
            }
            Place { start, at, radius }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::SimCore;
    use recreation_games::{Clock, Kind};
    use simulation_physics::Phase;

    const DT: f32 = 1.0 / 600.0;

    fn sim(aircraft: &str, ardupilot: bool) -> SimCore {
        let mut c = SimCore::new((simulation_aircraft::find(aircraft).unwrap().params)(), vec![], ardupilot, 9002);
        c.domain.places_on = true;
        c
    }

    /// Level flight straight at the place, from two radii away.
    fn fly_at(c: &mut SimCore, start: Start) {
        let p = *c.places.iter().find(|p| p.start == start).unwrap();
        c.domain.state.phase = Phase::Flying;
        c.domain.state.rot = Quat::IDENTITY;
        c.domain.state.pos = p.at + Vec3::Z * 2.0 * p.radius;
        c.domain.state.vel = Vec3::NEG_Z * 18.0;
        c.domain.state.used_mah = 200.0;
        c.domain.sticks.throttle = 0.6;
    }

    fn run(c: &mut SimCore, secs: f32) {
        for _ in 0..(secs / DT) as usize {
            c.step_standalone(DT);
        }
    }

    /// Flying into the place for tag starts it: the plane flies on, on its battery, and is it.
    #[test]
    fn flying_into_its_place_starts_tag() {
        let mut c = sim("t1s-ranger", false);
        fly_at(&mut c, Start::Tag);
        run(&mut c, 0.1);
        assert!(c.domain.game.is_none(), "not there yet");
        run(&mut c, 1.0);
        let g = c.domain.game.as_ref().expect("tag has started");
        assert_eq!(g.kind, Kind::Tag);
        assert!(matches!(g.clock, Clock::CountingDown { .. }), "{:?}", g.clock);
        assert_eq!(g.chaser(), Some(0));
        assert_eq!((c.domain.state.phase, c.domain.resets), (Phase::Flying, 0), "nobody picked it up");
        assert!(c.domain.state.used_mah >= 200.0, "on the battery it has");
        assert!(!c.places_open(), "no places in a game");
        // Kept in the air (the test has no pilot): GO comes, and the others throw.
        for _ in 0..80 {
            c.domain.state.pos.y = 60.0;
            c.domain.state.rot = Quat::IDENTITY;
            run(&mut c, 0.1);
        }
        let g = c.domain.game.as_ref().unwrap();
        assert!(matches!(g.clock, Clock::Running { .. }), "{:?}", g.clock);
        assert!(g.opponents.iter().any(|o| o.state.phase == Phase::Flying));
    }

    /// ArduPilot reads its arm switch all through a game that began in the air: off would drop the plane.
    #[test]
    fn ardupilot_stays_armed_when_tag_starts_in_the_air() {
        let mut c = sim("t1s-vtol", true);
        c.radio_arm = Some(true);
        fly_at(&mut c, Start::Tag);
        c.domain.direct = true;
        run(&mut c, 1.0);
        c.domain.direct = false;
        assert!(matches!(c.domain.game.as_ref().expect("tag has started").clock, Clock::CountingDown { .. }));
        assert_eq!(c.rc_channels()[4], 1900);
        assert!(c.domain.parked.is_empty(), "the game has the others' planes");
    }

    #[test]
    fn each_place_of_the_tricks_starts_its_own() {
        for aircraft in ["t1s-ranger", "seeker3-betaflight", "air65"] {
            for mode in Mode::ALL {
                let mut c = sim(aircraft, false);
                fly_at(&mut c, Start::Tricks(mode));
                run(&mut c, 1.0);
                assert_eq!(c.domain.tricks.as_ref().map(|t| t.mode), Some(mode), "{aircraft}");
            }
        }
    }

    /// A game that is stopped inside its place does not start again by itself; hidden, a place starts nothing.
    #[test]
    fn a_place_starts_a_game_as_the_plane_flies_in() {
        let mut c = sim("t1s-ranger", false);
        fly_at(&mut c, Start::Tag);
        run(&mut c, 0.7);
        assert!(c.domain.game.is_some());
        c.toggle_game(Kind::Tag);
        assert!(c.domain.game.is_none());
        run(&mut c, 0.1);
        assert!(c.domain.game.is_none(), "still in it");

        let mut c = sim("t1s-ranger", false);
        c.domain.places_on = false;
        fly_at(&mut c, Start::Tag);
        run(&mut c, 1.0);
        assert!(c.domain.game.is_none(), "hidden");
    }

    /// The overlay is only an overlay: with lessons on and the places shown, the plane flies as it
    /// does without them, to the bit.
    #[test]
    fn the_tricks_do_not_touch_the_flight() {
        for aircraft in ["t1s-ranger", "seeker3-betaflight", "air65"] {
            let fly = |tricks: bool| {
                let mut c = sim(aircraft, false);
                c.domain.places_on = tricks;
                if tricks {
                    c.next_tricks();
                }
                c.set_arm_switch(true);
                c.domain.sticks.throttle = 0.7;
                run(&mut c, 3.0);
                c.domain.sticks.roll = 1.0;
                run(&mut c, 2.0);
                format!("{:?}", c.domain.state)
            };
            assert_eq!(fly(false), fly(true), "{aircraft}");
        }
    }

    /// The places stand clear of a tree, and all start in reach of the field.
    #[test]
    fn the_places_are_over_the_trees() {
        let field = SimCore::field();
        let bare = lay_out(&field, Craft::Plane, &[]);
        let tree = Obstacle {
            pos: bare[0].at.with_y(0.0),
            radius: 3.0,
            top: bare[0].at.y + 5.0,
            bottom: 0.0,
            shape: Default::default(),
        };
        let wooded = lay_out(&field, Craft::Plane, &[tree]);
        assert!(wooded[0].at.y - wooded[0].radius > tree.top);
        assert_eq!(wooded[1..], bare[1..]);
        assert!(field.arena().contains(bare[0].at), "the place for tag is in its arena");
    }
}

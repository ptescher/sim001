//! How each trick looks and feels: a toy craft that flies it, and where the sticks are, step by
//! step. For a picture next to the words: from the cockpit, no line in the sky shows a flip.

use crate::{Craft, Trick};
use glam::{Quat, Vec3};

/// Where the sticks go (-1 to 1; the throttle from 0). `pitch` is positive for a pull.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    pub roll: f32,
    pub pitch: f32,
    pub throttle: f32,
}

/// The toy at one moment. (Its loops have a radius of 1. +Y up, and it starts off to -Z.)
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub at: Vec3,
    pub rot: Quat,
    pub hold: Hold,
}

/// What a view shows now: the trick, and the step of it that is next (all of them if `None`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Demo {
    pub trick: Trick,
    pub craft: Craft,
    pub step: Option<usize>,
}

impl Demo {
    /// The toy all through the trick, for each of its steps.
    pub fn poses(&self) -> Vec<Vec<Pose>> {
        flight(self.trick, self.craft)
    }
}

/// What the toy does in one step: it pitches and rolls this far (degrees) while it flies `far`
/// ahead, and is carried `up` (by the rotors of a quadcopter that hops).
struct Move {
    pitch: f32,
    roll: f32,
    far: f32,
    up: f32,
    hold: Hold,
}

const fn go(pitch: f32, roll: f32, far: f32, hold: (f32, f32, f32)) -> Move {
    Move { pitch, roll, far, up: 0.0, hold: Hold { roll: hold.0, pitch: hold.1, throttle: hold.2 } }
}

const fn hop(up: f32, pitch: f32, roll: f32, hold: (f32, f32, f32)) -> Move {
    Move { up, ..go(pitch, roll, 0.0, hold) }
}

/// One move for each of `lessons::steps`.
fn moves(trick: Trick, craft: Craft) -> Vec<Move> {
    // How far a loop of radius 1 goes in so many degrees.
    let pull = |deg: f32, hold| go(deg, 0.0, deg.to_radians(), hold);
    let level = (0.0, 0.0, 0.6);
    let ready = go(0.0, 0.0, 0.8, level);
    let hover = hop(0.0, 0.0, 0.0, (0.0, 0.0, 0.45));
    let catch = |pitch, roll| hop(-0.3, pitch, roll, (0.0, 0.0, 0.6));
    let burst = || hop(0.9, 0.0, 0.0, (0.0, 0.0, 1.0));
    match (trick, craft) {
        (Trick::Roll | Trick::DoubleRoll, Craft::Plane) => vec![
            ready,
            go(10.0, 0.0, 0.5, (0.0, 0.3, 0.8)),
            go(0.0, 150.0, 1.0, (1.0, 0.0, 0.8)),
            go(0.0, 180.0, 1.2, (1.0, -0.2, 0.8)),
            go(0.0, 30.0, 0.8, (0.0, 0.0, 0.7)),
        ],
        (Trick::Loop, Craft::Plane) => vec![
            ready,
            pull(90.0, (0.0, 0.5, 1.0)),
            pull(90.0, (0.0, 0.5, 1.0)),
            pull(110.0, (0.0, 0.5, 0.3)),
            pull(70.0, (0.0, 0.2, 0.6)),
        ],
        (Trick::Inverted, _) => vec![
            ready,
            go(10.0, 0.0, 0.5, (0.0, 0.3, 0.8)),
            go(0.0, 180.0, 1.0, (1.0, 0.0, 0.8)),
            go(0.0, 0.0, 2.0, (0.0, -0.4, 0.9)),
            go(0.0, 180.0, 1.0, (1.0, 0.0, 0.8)),
        ],
        (Trick::Immelmann, _) => vec![
            ready,
            pull(90.0, (0.0, 0.5, 1.0)),
            pull(90.0, (0.0, 0.5, 1.0)),
            go(0.0, 180.0, 1.0, (1.0, 0.0, 0.9)),
            go(0.0, 0.0, 0.8, level),
        ],
        (Trick::SplitS, _) => vec![
            ready,
            go(0.0, 180.0, 0.8, (1.0, 0.0, 0.5)),
            pull(170.0, (0.0, 0.33, 0.15)),
            go(10.0, 0.0, 1.0, (0.0, 0.0, 0.6)),
        ],
        (Trick::HalfCuban, _) => vec![
            ready,
            pull(90.0, (0.0, 0.5, 1.0)),
            pull(135.0, (0.0, 0.5, 0.8)),
            go(0.0, 180.0, 1.6, (1.0, 0.0, 0.4)),
            pull(45.0, (0.0, 0.4, 0.6)),
        ],
        // (The quadcopters flip on the spot, at the top of a hop.)
        (Trick::Roll | Trick::DoubleRoll, _) => {
            vec![hover, burst(), hop(0.3, 0.0, 330.0, (1.0, 0.0, 0.15)), catch(0.0, 30.0)]
        }
        (Trick::Loop, _) => vec![hover, burst(), hop(0.3, 330.0, 0.0, (0.0, 1.0, 0.15)), catch(30.0, 0.0)],
        (Trick::FrontFlip, _) => vec![hover, burst(), hop(0.3, -330.0, 0.0, (0.0, -1.0, 0.15)), catch(-30.0, 0.0)],
    }
}

/// How many poses a step has.
pub const POSES: usize = 24;

fn flight(trick: Trick, craft: Craft) -> Vec<Vec<Pose>> {
    let (mut at, mut rot) = (Vec3::ZERO, Quat::IDENTITY);
    moves(trick, craft)
        .iter()
        .map(|m| {
            (0..POSES)
                .map(|_| {
                    let pose = Pose { at, rot, hold: m.hold };
                    let part = 1.0 / POSES as f32;
                    // (+Y up, the nose to -Z: a pull turns about +X, and a roll to the right about -Z.)
                    rot = (rot
                        * Quat::from_rotation_x((m.pitch * part).to_radians())
                        * Quat::from_rotation_z(-(m.roll * part).to_radians()))
                    .normalize();
                    at += (rot * Vec3::NEG_Z * m.far + Vec3::Y * m.up) * part;
                    pose
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::steps;

    const CRAFT: [Craft; 3] = [Craft::Plane, Craft::Quad, Craft::Whoop];

    fn all(test: impl Fn(Trick, Craft, Vec<Vec<Pose>>)) {
        for craft in CRAFT {
            for &trick in craft.tricks() {
                test(trick, craft, flight(trick, craft));
            }
        }
    }

    /// Every step has its part of the picture, in one flight that ends the right way up.
    #[test]
    fn the_toy_flies_every_step() {
        all(|trick, craft, flight| {
            assert_eq!(flight.len(), steps(trick, craft).len(), "{trick:?} {craft:?}");
            let poses: Vec<Pose> = flight.concat();
            assert_eq!(poses[0].at, Vec3::ZERO);
            for w in poses.windows(2) {
                assert!(w[0].at.distance(w[1].at) < 0.3 && w[0].rot.angle_between(w[1].rot) < 0.4, "{trick:?} jumps");
            }
            let end = poses.last().unwrap();
            assert!((end.rot * Vec3::Y).y > 0.95, "{trick:?} {craft:?} ends upright");
        });
    }

    /// The sticks of the picture do what the words of the step say.
    #[test]
    fn the_sticks_do_what_the_words_say() {
        all(|trick, craft, flight| {
            for (step, part) in steps(trick, craft).iter().zip(&flight) {
                let hold = part[part.len() / 2].hold;
                let says = |words: &str| step.text.to_lowercase().contains(words);
                let what = format!("{trick:?} {craft:?} {:?}: {hold:?}", step.text);
                assert!(!says("full throttle") || hold.throttle == 1.0, "{what}");
                assert!(!says("burst of throttle") || hold.throttle > 0.8, "{what}");
                assert!(!says("throttle low") || hold.throttle < 0.3, "{what}");
                assert!(!says("throttle back") || hold.throttle < 0.4, "{what}");
                assert!(!says("roll stick all the way") || hold.roll.abs() == 1.0, "{what}");
                assert!(!says("half a roll") || hold.roll.abs() > 0.9, "{what}");
                assert!(!says("half way back") || hold.pitch == 0.5, "{what}");
                assert!(!says("all the way back") || hold.pitch == 1.0, "{what}");
                assert!(!says("all the way forward") || hold.pitch == -1.0, "{what}");
                assert!(!says("a third of the way") || (hold.pitch - 0.33).abs() < 0.01, "{what}");
                assert!(!says("centre the stick") || (hold.roll, hold.pitch) == (0.0, 0.0), "{what}");
            }
        });
    }

    /// The tricks look like themselves.
    #[test]
    fn the_toy_goes_where_the_trick_goes() {
        let end = |t, c: Craft| *flight(t, c).concat().last().unwrap();
        let ahead = |p: Pose| (p.rot * Vec3::NEG_Z).z;
        let split = end(Trick::SplitS, Craft::Whoop);
        assert!(split.at.y < -1.5 && ahead(split) > 0.95, "down, and back the way it came: {split:?}");
        let immelmann = end(Trick::Immelmann, Craft::Plane);
        assert!(immelmann.at.y > 1.5 && ahead(immelmann) > 0.95, "{immelmann:?}");
        let cuban = end(Trick::HalfCuban, Craft::Plane);
        assert!(cuban.at.y.abs() < 0.6 && ahead(cuban) > 0.95, "{cuban:?}");
        assert!(ahead(end(Trick::Loop, Craft::Plane)) < -0.95);
        // Upside down on the way, over the back and over the nose.
        for (trick, sign) in [(Trick::Loop, 1.0), (Trick::FrontFlip, -1.0)] {
            let poses = flight(trick, Craft::Whoop).concat();
            assert!(poses.iter().any(|p| (p.rot * Vec3::Y).y < -0.95));
            let quarter = poses.iter().find(|p| (p.rot * Vec3::Y).y < 0.3).unwrap();
            assert!((quarter.rot * Vec3::NEG_Z).y * sign > 0.9, "{trick:?}");
        }
    }
}

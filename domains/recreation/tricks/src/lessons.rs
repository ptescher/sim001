//! What the lessons say: the steps of each trick, when each is done, and the line to fly.
//!
//! A plane's pulls are half the stick: with all of it the T1-S stalls and snaps into a spin,
//! and with the throttle closed a third is enough.

use crate::{Craft, HOLD, Judge, Plane, Trick};
use glam::Vec3;
use std::f32::consts::PI;

/// The radius of a plane's loop (m).
pub const RADIUS: f32 = 12.0;

/// When a step is done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Until {
    /// Calm, upright and high enough for the trick.
    Ready,
    /// The nose this far up (degrees).
    Nose(f32),
    /// Pitched this far in the trick (degrees, negative for nose down).
    Pitched(f32),
    /// Rolled this far in the trick, to either side.
    Rolled(f32),
    /// Level upside down for this long (s).
    Held(f32),
    /// The judge calls the trick.
    Called,
}

impl Until {
    pub(crate) fn reached(self, judge: &Judge, plane: &Plane, height: f32) -> bool {
        let f = judge.figure;
        match self {
            Until::Ready => judge.calm() && plane.agl >= height,
            Until::Nose(deg) => (plane.rot * Vec3::NEG_Z).y > deg.to_radians().sin(),
            Until::Pitched(deg) if deg < 0.0 => f.is_some_and(|f| f.pitched <= deg),
            Until::Pitched(deg) => f.is_some_and(|f| f.pitched >= deg),
            Until::Rolled(deg) => f.is_some_and(|f| f.rolled.abs() >= deg),
            Until::Held(secs) => f.is_some_and(|f| f.held >= secs),
            Until::Called => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub text: &'static str,
    pub until: Until,
}

impl Step {
    /// The step in words, for a trick that starts at `height` (m).
    pub fn say(&self, height: f32) -> String {
        match self.until {
            Until::Ready => format!("Fly level at {height:.0} m or higher"),
            _ => self.text.into(),
        }
    }
}

const fn step(text: &'static str, until: Until) -> Step {
    Step { text, until }
}

const READY: Step = step("", Until::Ready);

/// The steps of `trick`. The last ends when the judge calls the trick.
pub fn steps(trick: Trick, craft: Craft) -> &'static [Step] {
    use Until::*;
    match (trick, craft) {
        (Trick::Roll | Trick::DoubleRoll, Craft::Plane) => {
            const {
                &[
                    READY,
                    step("Pull the nose up a little", Nose(8.0)),
                    step("Roll stick all the way to one side. Hold it", Rolled(120.0)),
                    step("Upside down: push a little, and keep rolling", Rolled(300.0)),
                    step("Wings level: centre the stick", Called),
                ]
            }
        }
        (Trick::Loop, Craft::Plane) => {
            const {
                &[
                    READY,
                    step("Full throttle. Pull the stick half way back. Hold it", Pitched(80.0)),
                    step("Keep the pull: over the top", Pitched(180.0)),
                    step("Throttle back. Keep the pull: down the other side", Pitched(290.0)),
                    step("Level out", Called),
                ]
            }
        }
        (Trick::Inverted, _) => {
            const {
                &[
                    READY,
                    step("Pull the nose up a little", Nose(8.0)),
                    step("Half a roll: stop upside down", Rolled(150.0)),
                    step("Push to hold the nose up. Stay for 3 seconds", Held(HOLD)),
                    step("Half a roll back", Called),
                ]
            }
        }
        (Trick::Immelmann, _) => {
            const {
                &[
                    READY,
                    step("Full throttle. Pull the stick half way back. Hold it", Pitched(80.0)),
                    step("Keep the pull to the top", Pitched(165.0)),
                    step("Upside down at the top: half a roll", Rolled(150.0)),
                    step("Wings level: you fly back the way you came", Called),
                ]
            }
        }
        (Trick::SplitS, _) => {
            const {
                &[
                    READY,
                    step("Half a roll: stop upside down", Rolled(150.0)),
                    step("Throttle back. Pull gently, a third of the way: down and round", Pitched(150.0)),
                    step("Level out: you fly back the way you came", Called),
                ]
            }
        }
        (Trick::HalfCuban, _) => {
            const {
                &[
                    READY,
                    step("Full throttle. Pull the stick half way back. Hold it", Pitched(80.0)),
                    step("Over the top, until the nose points down at 45 degrees", Pitched(215.0)),
                    step("On the way down: half a roll", Rolled(150.0)),
                    step("Pull out level", Called),
                ]
            }
        }
        (Trick::Roll | Trick::DoubleRoll, Craft::Whoop) => {
            const {
                &[
                    READY,
                    step("A short burst of throttle: climb", Rolled(20.0)),
                    step("Throttle low. Roll stick all the way to one side", Rolled(300.0)),
                    step("Centre the stick, and catch it with the throttle", Called),
                ]
            }
        }
        (Trick::Loop, Craft::Whoop) => {
            const {
                &[
                    READY,
                    step("A short burst of throttle: climb", Pitched(20.0)),
                    step("Throttle low. Pull the stick all the way back", Pitched(300.0)),
                    step("Centre the stick, and catch it with the throttle", Called),
                ]
            }
        }
        (Trick::FrontFlip, _) => {
            const {
                &[
                    READY,
                    step("A short burst of throttle: climb", Pitched(-20.0)),
                    step("Throttle low. Push the stick all the way forward", Pitched(-300.0)),
                    step("Centre the stick, and catch it with the throttle", Called),
                ]
            }
        }
    }
}

/// The line of `trick` for a loop of radius 1: `z` ahead, `y` up, `x` to the right, from the
/// plane. (A roll goes straight on: its line is a corkscrew, to show the roll.)
pub fn line(trick: Trick) -> Vec<Vec3> {
    let at = |z: f32, y: f32| Vec3::new(0.0, y, z);
    // A part of a circle that starts at `from`, level and ahead, and goes `deg` round, up or down.
    let arc = |deg: f32, up: f32| {
        let n = (deg / 10.0).ceil() as usize;
        (0..=n).map(move |i| {
            let a = (deg * i as f32 / n as f32).to_radians();
            at(1.0 + a.sin(), up * (1.0 - a.cos()))
        })
    };
    let start = [Vec3::ZERO];
    let corkscrew = |turns: f32| {
        let n = (turns * 24.0) as usize;
        (0..=n).map(move |i| {
            let a = 2.0 * PI * i as f32 / 24.0;
            Vec3::new(0.12 * a.sin(), 0.12 * (1.0 - a.cos()), 0.5 + 2.0 * i as f32 / 24.0)
        })
    };
    let mut line: Vec<Vec3> = start.into();
    match trick {
        Trick::Roll => line.extend(corkscrew(1.0)),
        Trick::DoubleRoll => line.extend(corkscrew(2.0)),
        Trick::Loop => line.extend(arc(360.0, 1.0)),
        Trick::FrontFlip => line.extend(arc(360.0, -1.0)),
        Trick::Inverted => line.extend((1..=20).map(|i| at(i as f32 * 0.25, 0.0))),
        Trick::Immelmann => line.extend(arc(180.0, 1.0).chain([at(-1.0, 2.0)])),
        Trick::SplitS => line.extend(arc(180.0, -1.0).chain([at(-1.0, -2.0)])),
        Trick::HalfCuban => {
            line.extend(arc(225.0, 1.0));
            // Down at 45° to the height it began at, and level.
            let top = line[line.len() - 1];
            line.push(at(top.z - top.y, 0.0));
            line.push(at(top.z - top.y - 1.0, 0.0));
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every trick has steps that start with height and end with the judge's call, and a line that
    /// starts at the plane.
    #[test]
    fn every_trick_can_be_taught() {
        for craft in [Craft::Plane, Craft::Whoop] {
            for &t in craft.tricks() {
                let s = steps(t, craft);
                assert_eq!((s[0].until, s[s.len() - 1].until), (Until::Ready, Until::Called), "{t:?}");
                assert!(s[1..].iter().all(|s| !s.text.is_empty()));
                assert_eq!(line(t)[0], Vec3::ZERO);
            }
        }
    }

    /// The lines end where the tricks do: a loop where it began, an Immelmann above, a split S below.
    #[test]
    fn the_lines_end_where_the_tricks_do() {
        let end = |t| *line(t).last().unwrap();
        assert!(end(Trick::Loop).distance(Vec3::Z) < 1e-3);
        assert!(end(Trick::Immelmann).distance(Vec3::new(0.0, 2.0, -1.0)) < 1e-3);
        assert!(end(Trick::SplitS).distance(Vec3::new(0.0, -2.0, -1.0)) < 1e-3);
        assert!(end(Trick::HalfCuban).y.abs() < 1e-3);
    }
}

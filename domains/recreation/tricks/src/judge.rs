//! The judge: which trick a plane just flew, and how well, from its attitude and position alone.
//!
//! A figure is all the plane does from the moment it leaves calm, upright flight until it is back
//! in it. The judge adds up how far the plane pitched and rolled about its own axes on the way,
//! and what it had done when it was first upside down tells a half loop from a half roll.

use crate::{Craft, Plane, Trick};
use glam::{Quat, Vec3};

/// Calm: upright within about 35° of bank, the nose within about 37° of level, and turning slowly (rad/s).
const UPRIGHT: f32 = 0.82;
const LEVEL_NOSE: f32 = 0.6;
const SLOW: f32 = 1.5;
/// It has to stay calm this long (s) for a figure to be over.
const CALM: f32 = 0.2;
/// A plane is upside down with its belly this far up (the y of its up axis).
const INVERTED: f32 = -0.5;
/// Inverted flight: this close to upside down and level, for this long (s).
const HOLD_UP: f32 = -0.8;
const HOLD_NOSE: f32 = 0.5;
pub const HOLD: f32 = 3.0;

/// A trick the judge saw, and its stars, 1 to 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flown {
    pub trick: Trick,
    pub stars: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Flown(Flown),
    /// The plane was upside down and is upright again, and it was no trick the judge knows.
    Unknown,
    /// The plane left calm flight and came back without being upside down (a steep turn).
    Nothing,
}

/// What the plane has done since it left calm flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figure {
    /// Degrees about its own axes, from wings level and nose level: nose up, and roll to the right.
    pub pitched: f32,
    pub rolled: f32,
    /// It has been upside down, and got there by a half roll (or by a half loop).
    pub inverted: Option<By>,
    /// How long it has flown level upside down (s).
    pub held: f32,
    /// Inverted flight has been called in this figure: rolling out of it is not another trick.
    called: bool,
    from: (Vec3, Vec3),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Loop,
    Roll,
}

#[derive(Clone, Debug)]
pub struct Judge {
    craft: Craft,
    last: Option<Quat>,
    rate: f32,
    calm_for: f32,
    /// It has been calm since it took off: a figure starts from there.
    settled: bool,
    pub figure: Option<Figure>,
}

/// The direction of `v` over the ground.
pub fn flat(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z).normalize_or_zero()
}

/// Nose up and bank to the right, in degrees.
fn attitude(rot: Quat) -> (f32, f32) {
    let (fwd, right, up) = (rot * Vec3::NEG_Z, rot * Vec3::X, rot * Vec3::Y);
    (fwd.y.clamp(-1.0, 1.0).asin().to_degrees(), (-right.y).atan2(up.y).to_degrees())
}

impl Judge {
    pub fn new(craft: Craft) -> Judge {
        Judge { craft, last: None, rate: 0.0, calm_for: 0.0, settled: false, figure: None }
    }

    /// The plane has flown calmly for a moment: it is ready to start.
    pub fn calm(&self) -> bool {
        self.calm_for >= CALM
    }

    /// Looks at the plane `dt` seconds after the last look.
    pub fn watch(&mut self, plane: &Plane, dt: f32) -> Option<Call> {
        if !plane.flying {
            *self = Judge::new(self.craft);
            return None;
        }
        let turned = self.last.map_or(Vec3::ZERO, |last| {
            let q = last.inverse() * plane.rot;
            (if q.w < 0.0 { -q } else { q }).to_scaled_axis()
        });
        self.last = Some(plane.rot);
        if dt > 0.0 {
            // (Smoothed over a twentieth of a second: a bump is not a figure.)
            self.rate += (turned.length() / dt - self.rate) * (dt / 0.05).min(1.0);
        }
        let (fwd, up) = (plane.rot * Vec3::NEG_Z, plane.rot * Vec3::Y);
        let calm = up.y > UPRIGHT && fwd.y.abs() < LEVEL_NOSE && self.rate < SLOW;
        self.calm_for = if calm { self.calm_for + dt } else { 0.0 };
        self.settled |= self.calm();
        let (nose, bank) = attitude(plane.rot);

        let Some(f) = &mut self.figure else {
            if !calm && self.settled {
                self.figure = Some(Figure {
                    pitched: nose,
                    rolled: bank,
                    inverted: None,
                    held: 0.0,
                    called: false,
                    from: (plane.pos, flat(fwd)),
                });
            }
            return None;
        };
        f.pitched += turned.x.to_degrees();
        f.rolled -= turned.z.to_degrees();
        if up.y < INVERTED && f.inverted.is_none() {
            f.inverted = Some(if f.rolled.abs() < 90.0 { By::Loop } else { By::Roll });
        }
        f.held = if up.y < HOLD_UP && fwd.y.abs() < HOLD_NOSE { f.held + dt } else { 0.0 };
        if f.held >= HOLD && !f.called {
            f.called = true;
            // (Flying on along the line it came in on.)
            let stars = stars(self.craft, Trick::Inverted, f.from, plane.pos, flat(fwd));
            return Some(Call::Flown(Flown { trick: Trick::Inverted, stars }));
        }
        if self.calm_for < CALM {
            return None;
        }
        let f = self.figure.take()?;
        let Some(by) = f.inverted else { return Some(Call::Nothing) };
        if f.called {
            return Some(Call::Nothing);
        }
        Some(match name(f.pitched - nose, f.rolled - bank, by) {
            Some(trick) => Call::Flown(Flown { trick, stars: stars(self.craft, trick, f.from, plane.pos, flat(fwd)) }),
            None => Call::Unknown,
        })
    }
}

/// The trick that pitches and rolls a plane this far in all (degrees).
fn name(pitched: f32, rolled: f32, by: By) -> Option<Trick> {
    let (p, r) = (pitched, rolled.abs());
    if p.abs() < 130.0 && r >= 630.0 {
        Some(Trick::DoubleRoll)
    } else if p.abs() < 130.0 && r >= 270.0 {
        Some(Trick::Roll)
    } else if r < 90.0 && p >= 270.0 {
        Some(Trick::Loop)
    } else if r < 90.0 && p <= -270.0 {
        Some(Trick::FrontFlip)
    } else if !(110.0..250.0).contains(&r) {
        None
    } else if by == By::Roll && (120.0..240.0).contains(&p) {
        Some(Trick::SplitS)
    } else if by == By::Loop && (120.0..225.0).contains(&p) {
        Some(Trick::Immelmann)
    } else if by == By::Loop && (225.0..330.0).contains(&p) {
        Some(Trick::HalfCuban)
    } else {
        None
    }
}

/// Three stars come out on the heading and at the height the trick should end on; one is just done.
fn stars(craft: Craft, trick: Trick, from: (Vec3, Vec3), to: Vec3, heading: Vec3) -> u8 {
    let turned = from.1.angle_between(heading).to_degrees();
    let climbed = (to.y - from.0.y) / craft.size();
    let (off_heading, off_height) = match trick {
        Trick::Roll | Trick::DoubleRoll | Trick::Inverted => (turned, climbed.min(0.0) / 12.0),
        Trick::Loop | Trick::FrontFlip => (turned, climbed / 15.0),
        Trick::Immelmann | Trick::SplitS => (180.0 - turned, 0.0),
        Trick::HalfCuban => (180.0 - turned, climbed / 25.0),
    };
    match (off_heading.abs() / 45.0).max(off_height.abs()) {
        e if e < 0.4 => 3,
        e if e < 0.9 => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Flyer;

    fn seen(fly: impl FnOnce(&mut Flyer)) -> Vec<Call> {
        let mut f = Flyer::new(Craft::Plane);
        f.straight(1.0);
        fly(&mut f);
        f.straight(1.0);
        f.calls
    }

    fn trick(fly: impl FnOnce(&mut Flyer)) -> Flown {
        match seen(fly)[..] {
            [Call::Flown(f)] => f,
            ref other => panic!("one trick, not {other:?}"),
        }
    }

    #[test]
    fn each_trick_has_its_name() {
        assert_eq!(trick(|f| f.roll(360.0)), Flown { trick: Trick::Roll, stars: 3 });
        assert_eq!(trick(|f| f.roll(-360.0)).trick, Trick::Roll);
        assert_eq!(trick(|f| f.roll(720.0)).trick, Trick::DoubleRoll);
        assert_eq!(trick(|f| f.pitch(360.0)), Flown { trick: Trick::Loop, stars: 3 });
        assert_eq!(trick(|f| f.pitch(-360.0)).trick, Trick::FrontFlip);
        assert_eq!(trick(|f| (f.pitch(180.0), f.roll(180.0)).0), Flown { trick: Trick::Immelmann, stars: 3 });
        assert_eq!(trick(|f| (f.roll(-180.0), f.pitch(180.0)).0), Flown { trick: Trick::SplitS, stars: 3 });
        let cuban = |f: &mut Flyer| {
            f.pitch(225.0);
            f.straight(0.5);
            f.roll(180.0);
            f.straight(0.5);
            f.pitch(45.0);
        };
        assert_eq!(trick(cuban).trick, Trick::HalfCuban);
    }

    /// Upside down for three seconds is called while it is flown, and the roll out is no other trick.
    #[test]
    fn inverted_flight_is_called_once() {
        let calls = seen(|f| {
            f.roll(180.0);
            f.straight(4.0);
            f.roll(180.0);
        });
        assert_eq!(calls, [Call::Flown(Flown { trick: Trick::Inverted, stars: 3 }), Call::Nothing]);
    }

    /// Steep turns, however many, pull as much as a loop and are none.
    #[test]
    fn a_steep_turn_is_no_trick() {
        let calls = seen(|f| {
            f.roll(65.0);
            f.pitch(720.0);
            f.roll(-65.0);
        });
        assert_eq!(calls, [Call::Nothing]);
    }

    #[test]
    fn upside_down_and_back_is_no_trick() {
        let calls = seen(|f| {
            f.roll(180.0);
            f.roll(-180.0);
        });
        assert_eq!(calls, [Call::Unknown]);
    }

    /// Fewer stars for a roll that comes out on another heading.
    #[test]
    fn a_crooked_roll_has_fewer_stars() {
        let crooked = |deg: f32| {
            trick(|f| {
                f.roll(180.0);
                f.yaw(deg);
                f.roll(180.0);
            })
            .stars
        };
        assert_eq!((crooked(5.0), crooked(30.0), crooked(60.0)), (3, 2, 1));
    }

    /// A crash or a landing ends the figure.
    #[test]
    fn a_plane_on_the_ground_flies_no_trick() {
        let mut f = Flyer::new(Craft::Plane);
        f.straight(1.0);
        f.pitch(200.0);
        f.plane.flying = false;
        f.straight(1.0);
        f.plane.flying = true;
        f.pitch(160.0);
        f.straight(1.0);
        assert!(!f.calls.iter().any(|c| matches!(c, Call::Flown(_))), "{:?}", f.calls);
    }
}

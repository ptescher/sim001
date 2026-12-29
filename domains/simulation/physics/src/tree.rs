//! Flying into a tree. Its crown is branches, which bend and push back, round a trunk that hardly
//! gives: a gentle touch bounces the aircraft off a little, slows it and turns it, and only a hard
//! hit is a crash.
//!
//! The push is a force over a few hundredths of a second (a spring and a damper, as the ground's
//! contacts are), not a jump in speed, so an autopilot's accelerometers feel what happens to it.

use crate::{Obstacle, Shape};
use glam::{Quat, Vec2, Vec3};

/// Meeting the branches faster than this, square on (m/s), is a crash; so is the trunk.
pub const BRANCHES_CRASH: f32 = 6.0;
pub const TRUNK_CRASH: f32 = 3.5;

/// How far a crown's branches reach from the trunk, for each metre of the tree's height, as the 3D
/// view draws them on average.
pub const CONIFER_REACH: f32 = 0.15;
pub const BROADLEAF_REACH: f32 = 0.2;

/// The obstacle a tree is: `height` m tall, standing on the ground at `foot`.
pub fn obstacle(foot: Vec3, height: f32, conifer: bool) -> Obstacle {
    let (shape, reach) = if conifer { (Shape::Conifer, CONIFER_REACH) } else { (Shape::Broadleaf, BROADLEAF_REACH) };
    // (An aspen is drawn a fifth shorter than it says.)
    let drawn = if conifer { 0.95 } else { 0.8 };
    Obstacle { pos: foot, radius: height * reach, top: foot.y + height * drawn, bottom: foot.y - 1.0, shape }
}

/// How branches, and a trunk, push back: how fast they spring (rad/s) and how much of the bounce
/// they swallow (1: all of it). By the aircraft's own mass, so that a whoop and a plane bounce alike.
const BRANCHES_SPRING: f32 = 14.0;
const TRUNK_SPRING: f32 = 40.0;
const WALL_SPRING: f32 = 80.0;
/// A thin wall (or ceiling, or tabletop) is stiffer, so that nothing that survives the hit gets as far
/// as the middle of it, where it would come out on the other side; but no stiffer than the steps of the
/// physics can follow.
const STIFFEST: f32 = 400.0;
const DAMPING: f32 = 0.3;
/// Twigs dragging along the airframe slow it by this much of its speed past them each second, and
/// turn it by this much (rad/s² for each m/s²).
const DRAG: f32 = 2.0;
const TURN: f32 = 2.0;

/// The crown starts at this much of a tree's height (the 3D view's spruces have bare trunks below 16 to
/// 40 % of it), and its trunk is this much of it thick.
const CONIFER_BASE: f32 = 0.22;
const BROADLEAF_BASE: f32 = 0.35;
const TRUNK: f32 = 0.0125;

/// One place where an aircraft is against a tree.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    /// Out of the tree (unit).
    pub out: Vec3,
    /// How far in the aircraft is (m).
    pub depth: f32,
    pub trunk: bool,
}

/// Where an aircraft at `pos` that reaches `reach` m round it is against the tree `o`: its
/// branches, its trunk, both or neither.
pub fn touches(o: &Obstacle, pos: Vec3, reach: f32) -> impl Iterator<Item = Touch> + use<> {
    let d = pos - o.pos;
    let far = o.radius + reach;
    let near = d.x * d.x + d.z * d.z < far * far && pos.y < o.top + reach && pos.y > o.bottom;
    let (crown, trunk) = if near { (crown(o, pos), trunk(o, pos)) } else { (None, None) };
    [(crown, false), (trunk, true)].into_iter().filter_map(move |(at, trunk)| {
        let (out, gap) = at?;
        (gap < reach).then_some(Touch { out, depth: reach - gap, trunk })
    })
}

/// The way out of the crown, and how far it is to its surface (m; below 0 inside).
fn crown(o: &Obstacle, pos: Vec3) -> Option<(Vec3, f32)> {
    let foot = o.pos.y;
    let height = o.top - foot;
    let side = Vec3::new(pos.x - o.pos.x, 0.0, pos.z - o.pos.z);
    let from_trunk = side.length();
    match o.shape {
        Shape::Solid | Shape::Block { .. } => None,
        Shape::Conifer => {
            let base = foot + CONIFER_BASE * height;
            let tall = o.top - base;
            // The cone's side leans in: its way out points up a little.
            let slant = tall.hypot(o.radius);
            let (across, up) = (tall / slant, o.radius / slant);
            let at = o.radius * (1.0 - (pos.y - base) / tall);
            let beside = (from_trunk - at) * across;
            let below = base - pos.y;
            Some(if below > beside {
                (Vec3::NEG_Y, below)
            } else {
                (side.normalize_or(Vec3::X) * across + Vec3::Y * up, beside)
            })
        }
        Shape::Broadleaf => {
            let base = foot + BROADLEAF_BASE * height;
            let radii = Vec3::new(o.radius, 0.5 * (o.top - base), o.radius);
            let q = Vec3::new(side.x, pos.y - 0.5 * (o.top + base), side.z);
            let (k, slope) = ((q / radii).length(), (q / (radii * radii)).length());
            if slope < 1e-4 {
                return Some((Vec3::Y, -radii.min_element()));
            }
            Some(((q / (radii * radii)) / slope, k * (k - 1.0) / slope))
        }
    }
}

fn trunk(o: &Obstacle, pos: Vec3) -> Option<(Vec3, f32)> {
    let side = Vec3::new(pos.x - o.pos.x, 0.0, pos.z - o.pos.z);
    let thick = TRUNK * (o.top - o.pos.y);
    let tree = matches!(o.shape, Shape::Conifer | Shape::Broadleaf);
    (tree && pos.y < o.top).then(|| (side.normalize_or(Vec3::X), side.length() - thick))
}

/// What a tree does to an aircraft that is against it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Push {
    /// The push (m/s², world frame).
    pub accel: Vec3,
    /// How it turns the airframe (rad/s², world frame).
    pub turn: Vec3,
}

/// The push of the tree `o` on an aircraft at `pos` moving at `vel`, reaching `reach` m round it;
/// or the speed (m/s) of a hit hard enough to be a crash (`survives`: the aircraft's own limit).
pub fn push(o: &Obstacle, pos: Vec3, vel: Vec3, reach: f32, survives: Option<f32>) -> Result<Push, f32> {
    let mut all = Push::default();
    for t in touches(o, pos, reach) {
        let (spring, crash) = if t.trunk { (TRUNK_SPRING, TRUNK_CRASH) } else { (BRANCHES_SPRING, BRANCHES_CRASH) };
        all.add(&t, vel, spring, survives.unwrap_or(crash))?;
    }
    Ok(all)
}

impl Push {
    /// Against `t`, which springs back at `spring` (rad/s): or the speed of a hit faster than `most`.
    fn add(&mut self, t: &Touch, vel: Vec3, spring: f32, most: f32) -> Result<(), f32> {
        let inward = -vel.dot(t.out);
        if inward > most {
            return Err(inward);
        }
        let along = vel + t.out * inward;
        let drag = -along * DRAG;
        self.accel += t.out * (spring * spring * t.depth + 2.0 * DAMPING * spring * inward).max(0.0) + drag;
        // The twigs hold the side of the airframe that is in them.
        self.turn += (-t.out).cross(drag) * TURN;
        Ok(())
    }
}

/// The push of the wall of a building, or of its underside, for an aircraft that survives it at up to
/// `most` (m/s).
pub fn push_off_wall(o: &Obstacle, pos: Vec3, vel: Vec3, reach: f32, most: f32) -> Result<Push, f32> {
    let side = Vec3::new(pos.x - o.pos.x, 0.0, pos.z - o.pos.z);
    let mut push = Push::default();
    let far = o.radius + reach;
    if side.length_squared() >= far * far {
        return Ok(push);
    }
    let ((out, gap), half) = match o.shape {
        Shape::Block { half, yaw } => (off_block(side, half, yaw), half.min_element()),
        _ => ((side.normalize_or(Vec3::X), side.length() - o.radius), o.radius),
    };
    // Its underside is the nearer way out for what comes from below, and all there is below it.
    let below = o.bottom - pos.y;
    let (out, gap, half) = match below > gap {
        true if gap < 0.0 => (Vec3::NEG_Y, below, 0.5 * (o.top - o.bottom)),
        // Past its edge and below it: round the corner.
        true => return Ok(push),
        false if below > 0.0 => return Ok(push),
        false => (out, gap, half),
    };
    if gap < reach {
        let spring = (most / (0.7 * half)).clamp(WALL_SPRING, STIFFEST);
        push.add(&Touch { out, depth: reach - gap, trunk: false }, vel, spring, most)?;
    }
    Ok(push)
}

/// The way out of a box from `side` of its middle, and how far it is to its nearest wall (m; below 0
/// inside).
fn off_block(side: Vec3, half: Vec2, yaw: f32) -> (Vec3, f32) {
    let turn = Quat::from_rotation_y(yaw);
    let at = turn.inverse() * side;
    let past = Vec2::new(at.x.abs() - half.x, at.z.abs() - half.y);
    let beside = past.max(Vec2::ZERO);
    let (way, gap) = if beside != Vec2::ZERO {
        (beside.normalize(), beside.length())
    } else if past.x > past.y {
        (Vec2::X, past.x)
    } else {
        (Vec2::Y, past.y)
    };
    (turn * Vec3::new(way.x.copysign(at.x), 0.0, way.y.copysign(at.z)), gap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Environment, Flat, FlightState, Obstacles, Phase, Start, step};
    use simulation_aircraft::{ActuatorCommands, AircraftParams, air65, t1s_ranger};

    const DT: f32 = 1.0 / 600.0;

    fn spruce() -> Obstacle {
        Obstacle { pos: Vec3::ZERO, radius: 3.0, top: 20.0, bottom: -1.0, shape: Shape::Conifer }
    }

    fn aspen() -> Obstacle {
        Obstacle { pos: Vec3::ZERO, radius: 3.0, top: 15.0, bottom: -1.0, shape: Shape::Broadleaf }
    }

    fn flying(p: &AircraftParams, pos: Vec3, vel: Vec3) -> FlightState {
        let mut s = FlightState::new(p, &Start { pos: Vec3::ZERO, heading: 0.0 });
        s.carry = None;
        s.phase = Phase::Flying;
        (s.pos, s.vel) = (pos, vel);
        s
    }

    /// Flies `s` at `o` with the motors off for `seconds`, and says the fastest it went away (+x)
    /// and the hardest push it felt (m/s²).
    fn fly(p: &AircraftParams, s: &mut FlightState, o: Obstacle, seconds: f32) -> (f32, f32) {
        let (mut away, mut push) = (f32::MIN, 0.0f32);
        let o = Obstacles::new(vec![o]);
        for _ in 0..(seconds / DT) as usize {
            step(p, s, &ActuatorCommands::default(), &Environment::default(), &Flat, &o, DT);
            away = away.max(s.vel.x);
            push = push.max(s.specific_force.length());
        }
        (away, push)
    }

    #[test]
    fn a_gentle_touch_bounces_off_a_little() {
        for p in [air65::params(), t1s_ranger::params()] {
            for o in [spruce(), aspen()] {
                let mut s = flying(&p, Vec3::new(4.0, 9.0, 0.0), Vec3::new(-4.0, 0.0, 0.0));
                let (away, push) = fly(&p, &mut s, o, 1.0);
                assert_eq!(s.phase, Phase::Flying, "{:?}: {}", o.shape, s.crash_reason);
                assert!((0.3..3.0).contains(&away), "{:?}: comes back at {away:.1} m/s", o.shape);
                assert!(push > 10.0 && push < 150.0, "the accelerometers feel it: {push:.0} m/s²");
            }
        }
    }

    #[test]
    fn a_hard_hit_is_a_crash() {
        let p = t1s_ranger::params();
        for o in [spruce(), aspen()] {
            let mut s = flying(&p, Vec3::new(4.0, 9.0, 0.0), Vec3::new(-10.0, 0.0, 0.0));
            fly(&p, &mut s, o, 0.5);
            assert_eq!(s.phase, Phase::Crashed);
            assert!(s.crash_reason.starts_with("Hit a tree"), "{}", s.crash_reason);
        }
    }

    /// The whoop survives that hit, and the trunk: it falls out of the tree on the side it came from.
    #[test]
    fn a_whoop_survives_a_hard_hit() {
        let p = air65::params();
        for (o, from, speed) in [
            (spruce(), Vec3::new(4.0, 9.0, 0.0), 14.0),
            (aspen(), Vec3::new(4.0, 9.0, 0.0), 14.0),
            (aspen(), Vec3::new(1.0, 2.5, 0.0), 10.0),
        ] {
            let mut s = flying(&p, from, Vec3::X * -speed);
            let (away, _) = fly(&p, &mut s, o, 0.8);
            assert_eq!(s.phase, Phase::Flying, "{:?} at {speed}: {}", o.shape, s.crash_reason);
            assert!(away > 0.2 && s.pos.x > 0.0, "{:?} at {speed}: back at {away:.1} m/s, {}", o.shape, s.pos);
            let mut s = flying(&p, from, Vec3::X * -20.0);
            fly(&p, &mut s, o, 0.8);
            assert_eq!(s.phase, Phase::Crashed, "{:?} at 20", o.shape);
        }
    }

    /// Fast past the edge of a crown, the twigs only slow it: what counts is how square the hit is.
    #[test]
    fn brushing_past_at_speed_is_not_a_crash() {
        let p = t1s_ranger::params();
        // Its middle passes 10 cm outside the branches.
        let edge = (0..400)
            .map(|k| 0.01 * k as f32)
            .find(|&x| touches(&spruce(), Vec3::new(x, 9.0, 0.0), 0.0).next().is_none());
        let mut s = flying(&p, Vec3::new(edge.unwrap() + 0.1, 9.0, 6.0), Vec3::new(0.0, 0.0, -14.0));
        let clean = {
            let mut c = s.clone();
            fly(&p, &mut c, Obstacle { pos: Vec3::X * 500.0, ..spruce() }, 0.8);
            c.vel.length()
        };
        let (away, _) = fly(&p, &mut s, spruce(), 0.8);
        assert_eq!(s.phase, Phase::Flying, "{}", s.crash_reason);
        assert!(s.vel.length() < clean - 0.3, "slowed: {:.1} against {clean:.1} m/s", s.vel.length());
        assert!(away > 0.1, "and pushed aside: {away:.1} m/s");
    }

    /// A spruce is a cone, and neither tree has branches near the ground: the air there is free.
    #[test]
    fn the_air_beside_the_tip_and_under_the_crown_is_free() {
        for (o, pos) in [
            (spruce(), Vec3::new(2.0, 18.0, 0.0)),
            (spruce(), Vec3::new(1.5, 3.0, 0.0)),
            (aspen(), Vec3::new(1.5, 2.0, 0.0)),
        ] {
            assert!(touches(&o, pos, 0.03).next().is_none(), "{:?} at {pos}", o.shape);
        }
    }

    #[test]
    fn the_trunk_is_harder_than_the_branches() {
        let p = air65::params();
        // (The limits of an airframe that is not a whoop's.)
        let p = AircraftParams { survives: None, ..p };
        let mut s = flying(&p, Vec3::new(1.0, 2.5, 0.0), Vec3::new(-5.0, 0.0, 0.0));
        fly(&p, &mut s, aspen(), 0.4);
        assert_eq!(s.phase, Phase::Crashed, "5 m/s into the bare trunk");
        let mut s = flying(&p, Vec3::new(1.0, 2.5, 0.0), Vec3::new(-2.0, 0.0, 0.0));
        let (away, _) = fly(&p, &mut s, aspen(), 0.6);
        assert_eq!(s.phase, Phase::Flying, "2 m/s: {}", s.crash_reason);
        assert!(away > 0.2, "back at {away:.1} m/s");
    }

    /// Wherever it comes from, below the crash speed it never gets through to the other side.
    #[test]
    fn nothing_tunnels_through_the_middle() {
        let p = air65::params();
        for o in [spruce(), aspen()] {
            let alone = Obstacles::new(vec![o]);
            for y in [6.0, 8.0, 10.0, 12.0] {
                let mut s = flying(&p, Vec3::new(3.5, y, 0.0), Vec3::new(-5.5, 0.0, 0.0));
                for _ in 0..600 {
                    step(&p, &mut s, &ActuatorCommands::default(), &Environment::default(), &Flat, &alone, DT);
                    assert!(s.pos.is_finite() && s.vel.length() < 20.0);
                    assert!(s.pos.x > 0.0 || s.pos.y < 3.0, "{:?} from {y} m: through at {}", o.shape, s.pos);
                }
            }
        }
    }
}

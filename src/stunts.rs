//! A stand-in pilot that flies the tricks with the plane's own sticks, for the tests (`--expect` too).

use crate::sim::{SimCore, Sticks};
use recreation_tricks::{Craft, Judge, Plane, Trick};

/// Flies one trick, from level flight to level flight.
pub struct Stunt {
    trick: Trick,
    judge: Judge,
    /// How far into the trick it is (its own stages), and since when (s).
    stage: usize,
    since: f32,
}

impl Stunt {
    pub fn new(trick: Trick) -> Stunt {
        Stunt { trick, judge: Judge::new(Craft::Plane), stage: 0, since: 0.0 }
    }

    /// The sticks for the next `dt`, for a plane in MANUAL.
    pub fn fly(&mut self, c: &SimCore, dt: f32) -> Sticks {
        let s = &c.domain.state;
        self.judge.watch(&Plane { pos: s.pos, rot: s.rot, agl: 100.0, flying: true }, dt);
        self.since += dt;
        let (roll, pitch, _) = simulation_physics::euler(s.rot);
        let (p, q, _) = simulation_physics::body_rates(s.omega);
        let (pitched, rolled) = self.judge.figure.map_or((0.0, 0.0), |f| (f.pitched, f.rolled.abs()));
        let level = |nose: f32, throttle: f32| Sticks {
            roll: (-1.5 * roll - 0.15 * p).clamp(-1.0, 1.0),
            pitch: (2.0 * (nose.to_radians() - pitch) - 0.2 * q).clamp(-0.35, 0.35),
            yaw: 0.0,
            throttle,
        };
        let upside_down = |nose: f32| {
            let off = if roll > 0.0 { roll - std::f32::consts::PI } else { roll + std::f32::consts::PI };
            Sticks {
                roll: (-1.5 * off - 0.15 * p).clamp(-1.0, 1.0),
                pitch: (-2.0 * (nose.to_radians() - pitch) - 0.2 * q).clamp(-1.0, 1.0),
                yaw: 0.0,
                throttle: 0.9,
            }
        };
        let roll_on = Sticks { roll: 1.0, throttle: 0.8, ..Default::default() };
        // (Half the stick: all of it stalls the wing, and the plane snaps into a spin. With
        // the throttle closed, half is too much too.)
        let pull = |throttle: f32| Sticks { pitch: 0.5, roll: (-0.15 * p).clamp(-0.3, 0.3), throttle, yaw: 0.0 };
        // Each stage: what it does, and when it is done.
        let first = (level(4.0, 0.9), self.since > 2.0);
        let nose_up = (level(15.0, 0.9), pitch.to_degrees() > 12.0);
        let (sticks, done) = match (self.trick, self.stage) {
            (_, 0) => first,
            (Trick::Roll | Trick::Inverted, 1) => nose_up,
            (Trick::Roll, 2) => (roll_on, rolled > 325.0),
            (Trick::Inverted, 2) => (roll_on, rolled > 150.0),
            (Trick::Inverted, 3) => (upside_down(6.0), self.since > recreation_tricks::HOLD + 1.0),
            (Trick::Inverted, 4) => (roll_on, roll.abs() < 0.6),
            (Trick::Loop, 1) => (pull(1.0), pitched > 180.0),
            (Trick::Loop, 2) => (pull(0.4), pitched > 335.0),
            (Trick::Immelmann, 1) => (pull(1.0), pitched > 170.0),
            (Trick::Immelmann, 2) => (roll_on, rolled > 145.0),
            (Trick::SplitS, 1) => (roll_on, rolled > 130.0),
            (Trick::SplitS, 2) => (upside_down(0.0), self.since > 0.4),
            (Trick::SplitS, 3) => (Sticks { pitch: 0.3, ..pull(0.1) }, pitched > 160.0),
            (Trick::HalfCuban, 1) => (pull(1.0), pitched > 210.0),
            (Trick::HalfCuban, 2) => (Sticks { throttle: 0.3, ..roll_on }, rolled > 130.0),
            _ => (level(4.0, 0.7), false),
        };
        if done {
            (self.stage, self.since) = (self.stage + 1, 0.0);
        }
        sticks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::{Quat, Vec3};
    use recreation_tricks::Mode;
    use simulation_physics::Phase;

    /// Every lesson can be flown, with the T1-S on the real flight model, in the wind of the field.
    #[test]
    fn every_lesson_can_be_flown_with_the_t1s() {
        let mut c = SimCore::new((simulation_aircraft::find("t1s-ranger").unwrap().params)(), vec![], false, 9002);
        c.next_tricks();
        assert_eq!(c.domain.tricks.as_ref().unwrap().mode, Mode::Lessons);
        let dt = 1.0 / 600.0;
        for (i, &trick) in Craft::Plane.tricks().iter().enumerate() {
            c.domain.state.phase = Phase::Flying;
            (c.domain.state.pos, c.domain.state.vel) = (Vec3::new(0.0, 90.0, 0.0), Vec3::NEG_Z * 19.0);
            (c.domain.state.rot, c.domain.state.omega) = (Quat::IDENTITY, Vec3::ZERO);
            let mut stunt = Stunt::new(trick);
            let (mut low, mut high) = (90.0f32, 90.0f32);
            for _ in 0..(20.0 / dt) as usize {
                c.domain.sticks = stunt.fly(&c, dt);
                c.step_standalone(dt);
                (low, high) = (low.min(c.domain.state.pos.y), high.max(c.domain.state.pos.y));
                if c.domain.tricks.as_ref().unwrap().stars.len() > i {
                    break;
                }
            }
            let class = c.domain.tricks.as_ref().unwrap();
            println!("{trick:?}: {:?} stars, {low:.0} to {high:.0} m", class.stars.get(i));
            assert_eq!(class.stars.len(), i + 1, "{trick:?}: {:?}\n{}", class.prompt(), class.panel());
        }
        assert!(c.domain.tricks.as_ref().unwrap().over);
    }

    /// And with the whoop.
    #[test]
    fn every_lesson_can_be_flown_with_the_whoop() {
        fly_the_lessons("air65", Craft::Whoop, 0.45);
    }

    /// And with the Seeker 3, in the wind of the field.
    #[test]
    fn every_lesson_can_be_flown_with_the_seeker() {
        fly_the_lessons("seeker3-betaflight", Craft::Quad, 0.32);
    }

    /// Flies every lesson of a quadcopter in ACRO, from a hover in ANGLE at `hover` throttle, and each
    /// takes less height than the lesson asks for.
    fn fly_the_lessons(aircraft: &str, craft: Craft, hover: f32) {
        use crate::sim::FlightMode;
        let mut c = SimCore::new((simulation_aircraft::find(aircraft).unwrap().params)(), vec![], false, 9002);
        let dt = 1.0 / 600.0;
        c.next_tricks();
        c.set_arm_switch(true);
        for (i, &trick) in craft.tricks().iter().enumerate() {
            c.domain.state.pos.y = 60.0;
            (c.domain.state.vel, c.domain.state.rot, c.domain.state.omega) = (Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO);
            let mut judge = Judge::new(craft);
            let (mut from, mut low) = (60.0, 60.0f32);
            for step in 0..(8.0 / dt) as usize {
                let s = &c.domain.state;
                judge.watch(&Plane { pos: s.pos, rot: s.rot, agl: 60.0, flying: true }, dt);
                let f = judge.figure.map_or((0.0, 0.0), |f| (f.pitched, f.rolled));
                let (roll, pitch, round) = match trick {
                    Trick::Roll => (1.0, 0.0, f.1 > 320.0),
                    Trick::Loop => (0.0, 1.0, f.0 > 320.0),
                    Trick::FrontFlip => (0.0, -1.0, f.0 < -320.0),
                    _ if f.1 < 170.0 => (1.0, 0.0, false),
                    _ => (0.0, 1.0, f.0 > 140.0),
                };
                let start = (2.0 / dt) as usize;
                if step < start || round {
                    c.domain.mode = FlightMode::Angle;
                } else if step == start {
                    c.domain.mode = FlightMode::Acro;
                }
                if step <= start {
                    (from, low) = (c.domain.state.pos.y, c.domain.state.pos.y);
                }
                low = low.min(c.domain.state.pos.y);
                let turning = c.domain.mode == FlightMode::Acro;
                c.domain.sticks = Sticks {
                    roll: if turning { roll } else { 0.0 },
                    pitch: if turning { pitch } else { 0.0 },
                    yaw: 0.0,
                    throttle: if turning { 0.2 } else { hover },
                };
                c.step_standalone(dt);
                if c.domain.tricks.as_ref().unwrap().stars.len() > i {
                    break;
                }
            }
            let class = c.domain.tricks.as_ref().unwrap();
            println!("{craft:?} {trick:?}: {:?} stars, {:.1} m down", class.stars.get(i), from - low);
            assert_eq!(class.stars.len(), i + 1, "{trick:?}: {:?}\n{}", class.prompt(), class.panel());
            assert!(from - low < 0.6 * trick.height(craft), "{craft:?} {trick:?} needs {:.1} m", from - low);
        }
    }
}

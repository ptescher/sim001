//! A plane on rails for the tests: it turns about its own axes and flies where it points.

use crate::{Call, Class, Craft, Judge, Plane, Trick};
use glam::{Quat, Vec3};

const DT: f32 = 1.0 / 100.0;

pub struct Flyer {
    pub plane: Plane,
    craft: Craft,
    judge: Judge,
    pub calls: Vec<Call>,
    pub class: Option<Class>,
}

impl Flyer {
    pub fn new(craft: Craft) -> Flyer {
        let plane = Plane { pos: Vec3::Y * 60.0, rot: Quat::IDENTITY, agl: 60.0, flying: true };
        Flyer { plane, craft, judge: Judge::new(craft), calls: vec![], class: None }
    }

    pub fn class(&self) -> &Class {
        self.class.as_ref().unwrap()
    }

    fn turn(&mut self, axis: Vec3, deg: f32, secs: f32) {
        let n = (secs / DT).round() as usize;
        for _ in 0..n {
            self.plane.rot = (self.plane.rot * Quat::from_axis_angle(axis, (deg / n as f32).to_radians())).normalize();
            self.plane.pos += self.plane.rot * Vec3::NEG_Z * 18.0 * self.craft.size() * DT;
            self.calls.extend(self.judge.watch(&self.plane, DT));
            if let Some(c) = &mut self.class {
                c.watch(&self.plane, DT);
            }
        }
    }

    pub fn straight(&mut self, secs: f32) {
        self.turn(Vec3::X, 0.0, secs);
    }

    /// To the right, at 200° a second.
    pub fn roll(&mut self, deg: f32) {
        self.turn(Vec3::NEG_Z, deg, deg.abs() / 200.0);
    }

    /// Nose up, at 120° a second.
    pub fn pitch(&mut self, deg: f32) {
        self.turn(Vec3::X, deg, deg.abs() / 120.0);
    }

    pub fn yaw(&mut self, deg: f32) {
        self.turn(Vec3::NEG_Y, deg, deg.abs() / 60.0);
    }

    /// A whole trick, and a moment of level flight.
    pub fn fly(&mut self, t: Trick) {
        match t {
            Trick::Roll => self.roll(360.0),
            Trick::DoubleRoll => self.roll(720.0),
            Trick::Loop => self.pitch(360.0),
            Trick::FrontFlip => self.pitch(-360.0),
            Trick::Inverted => {
                self.roll(180.0);
                self.straight(3.5);
                self.roll(180.0);
            }
            Trick::Immelmann => {
                self.pitch(180.0);
                self.roll(180.0);
            }
            Trick::SplitS => {
                self.roll(180.0);
                self.pitch(180.0);
            }
            Trick::HalfCuban => {
                self.pitch(225.0);
                self.roll(180.0);
                self.pitch(45.0);
            }
        }
        self.straight(0.5);
    }
}

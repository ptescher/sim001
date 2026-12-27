//! What reaches the ear: the planes of the [`Scene`] as they sound from where the view is.
//!
//! A propeller is heard at its blades' rate, from the aircraft's own motors and props; its loudness
//! goes with its size and the cube of its speed. It is louder and higher as it spools up, quieter and duller with the distance, and
//! higher or lower as the plane comes or goes (Doppler).

use crate::synth::{Controls, Cue, ROTORS, Rotor, VOICES, Voice};
use bevy::math::{Quat, Vec3};
use simulation_aircraft::AircraftParams;
use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;
use visualization_engine::{Look, Pose, Scene};

const SPEED_OF_SOUND: f32 = 343.0;
/// A plane this far away (m) is half as loud as one at the ear; far beyond it, twice the distance
/// is half the sound pressure, as in the open air.
const HALF: f32 = 6.0;
/// Anything that seems to go faster than this (m/s) was put somewhere else: a reset, a new view.
const JUMP: f32 = 150.0;

/// The propellers of an aircraft, as far as they are heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Props {
    /// Each motor's turns a second at full throttle, and how loud it is then: 1 is a motor of the
    /// T1-S Ranger.
    motors: [(f32, f32); ROTORS],
    three_blades: bool,
}

impl Props {
    pub fn of(p: &AircraftParams) -> Self {
        let mut motors = [(0.0, 0.0); ROTORS];
        for (to, m) in motors.iter_mut().zip(&p.motors) {
            let radius = (m.disk_area / PI).sqrt();
            *to = (m.full_rps, strength(radius, m.full_rps, m.blades) / strength(0.0483, 560.0, 2));
        }
        Self { motors, three_blades: p.motors.first().is_some_and(|m| m.blades == 3) }
    }

    /// The propellers of one of the sim's aircraft, by its id.
    pub fn named(id: &str) -> Option<Self> {
        static ALL: LazyLock<Vec<(&str, Props)>> = LazyLock::new(|| {
            let of = |id| (id, Props::of(&(simulation_aircraft::find(id).unwrap().params)()));
            simulation_aircraft::ids().into_iter().map(of).collect()
        });
        ALL.iter().find(|(name, _)| *name == id).map(|(_, p)| *p)
    }

    /// The same on a pack that gives `k` of its full voltage: the motors turn that much slower.
    pub fn at_voltage(mut self, k: f32) -> Self {
        let k = k.clamp(0.0, 1.1);
        for (rps, loud) in &mut self.motors {
            *rps *= k;
            *loud *= k.powi(3);
        }
        self
    }

    /// How far to turn the sound up to hear this aircraft well, as anybody would: a whoop is some
    /// 20 dB quieter than a Ranger. It is the same for all planes at once, so they stay as loud
    /// against each other as they are.
    pub fn volume(&self) -> f32 {
        let loudest = self.motors.iter().fold(0.0f32, |a, m| a.max(m.1));
        if loudest > 0.0 { loudest.recip().clamp(0.25, 10.0) } else { 1.0 }
    }

    /// The propellers of the plane that the view draws, when nobody says which one it is.
    fn drawn(look: Look) -> Self {
        Self::named(match look {
            Look::T1s => "t1s-ranger",
            Look::Seeker3 => "seeker3",
            Look::Whoop => "air65",
        })
        .expect("one of the sim's aircraft")
    }
}

/// The sound pressure of a propeller, up to a factor: the noise of a blade goes with its area and
/// the sixth power of its speed (a dipole's, the theory for blades well below the speed of sound),
/// and the pressure with the root of that.
fn strength(radius: f32, rps: f32, blades: u8) -> f32 {
    (blades as f32).sqrt() * radius * (TAU * radius * rps).powi(3)
}

/// Something in motion, followed from frame to frame.
#[derive(Clone, Copy, Debug, Default)]
struct Track {
    at: Option<Vec3>,
    vel: Vec3,
}

impl Track {
    fn follow(&mut self, at: Vec3, dt: f32) {
        if let Some(before) = self.at
            && dt > 0.0
        {
            let v = (at - before) / dt;
            if v.length() > JUMP {
                self.vel = Vec3::ZERO;
            } else {
                // The physics' steps do not fit the frames, so the speed of one frame is rough.
                self.vel += (v - self.vel) * (1.0 - (-dt / 0.12).exp());
            }
        }
        self.at = Some(at);
    }
}

/// The ear, and what it remembers from the last frame.
#[derive(Clone, Debug, Default)]
pub struct Ear {
    me: Track,
    planes: [Track; VOICES],
    crashed: [Option<bool>; VOICES],
}

impl Ear {
    /// How loud something at `at` is for an ear at `ear`, and on which side it is.
    pub fn place(ear: (Vec3, Quat), at: Vec3) -> (f32, f32) {
        let to = at - ear.0;
        let d = to.length();
        // Something at the ear is on both sides of it.
        let pan = (ear.1 * Vec3::X).dot(to) / (d + 2.0) * 0.85;
        (HALF / (HALF + d), pan)
    }

    /// What is heard this frame from `ear` (where it is, and the way the view looks), and the
    /// planes that crashed. `props` are the propellers of each plane, where the source knows
    /// better than the view. `volume` is how far the propellers are turned up.
    pub fn listen(
        &mut self,
        scene: &Scene,
        ear: (Vec3, Quat),
        props: &[Option<Props>; VOICES],
        volume: f32,
        dt: f32,
    ) -> (Controls, Vec<(Cue, Vec3)>) {
        self.me.follow(ear.0, dt);
        let mut c = Controls { on: true, ..Default::default() };
        let mut cues = vec![];
        for (i, slot) in scene.vehicles.iter().enumerate().take(VOICES) {
            let Some(pose) = slot else {
                (self.planes[i], self.crashed[i]) = (Track::default(), None);
                continue;
            };
            self.planes[i].follow(pose.pos, dt);
            if pose.crashed && self.crashed[i] == Some(false) {
                cues.push((Cue::Crash, pose.pos));
            }
            self.crashed[i] = Some(pose.crashed);
            let props = props[i].unwrap_or_else(|| Props::drawn(pose.look()));
            c.voices[i] = self.voice(pose, i, props, volume, ear);
        }
        // The air past the ear: the wind where you stand, the plane's own speed in its nose.
        let v = (self.me.vel - scene.wind.at_sock).length();
        c.wind = 0.18 * (v / 30.0).powf(1.6).min(1.5);
        c.wind_cutoff = 250.0 + 35.0 * v;
        (c, cues)
    }

    fn voice(&self, pose: &Pose, i: usize, props: Props, volume: f32, ear: (Vec3, Quat)) -> Voice {
        let to = pose.pos - ear.0;
        let d = to.length();
        let (near, pan) = Self::place(ear, pose.pos);
        let vel = self.planes[i].vel;
        // How fast it goes away.
        let away = (vel - self.me.vel).dot(to.normalize_or_zero());
        let doppler = SPEED_OF_SOUND / (SPEED_OF_SOUND + away.clamp(-100.0, 100.0));
        let mut rotors = [Rotor::default(); ROTORS];
        if !pose.crashed {
            for ((r, spool), (rps, loud)) in rotors.iter_mut().zip(&pose.spool).zip(props.motors) {
                let s = spool.clamp(0.0, 1.0);
                *r = Rotor { rps: rps * s * doppler, gain: 0.4 * volume * loud * s.powi(3) * near };
            }
        }
        Voice {
            rotors,
            three_blades: props.three_blades,
            air: 0.04 * (vel.length() / 25.0).powi(2).min(2.0) * near,
            pan,
            cutoff: 900.0 + 14_000.0 * (-d / 120.0).exp(),
        }
    }
}

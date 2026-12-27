//! The synthesizer: turns [`Controls`] (what is heard now) and [`Cue`]s (what just happened) into
//! samples. It knows nothing of planes or of Bevy, so it runs in tests and writes files.
//!
//! It runs on the audio thread: it does not allocate once it is made, but for a cue that finds
//! more of them playing than ever before.

use std::f32::consts::TAU;
use std::sync::LazyLock;

/// Samples a second, on each side.
pub const RATE: u32 = 48_000;
/// The planes that can be heard at once, and the propellers of each.
pub const VOICES: usize = visualization_engine::model::PLANES;
pub const ROTORS: usize = 4;
/// The controls are read and their ramps are set once for this many samples (1.3 ms).
pub const BLOCK: usize = 64;

/// One propeller as the ear gets it: its turns a second (Doppler and all), and how loud.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rotor {
    pub rps: f32,
    pub gain: f32,
}

/// One plane as the ear gets it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voice {
    pub rotors: [Rotor; ROTORS],
    /// Three blades to a propeller, not two.
    pub three_blades: bool,
    /// The air over the airframe.
    pub air: f32,
    /// -1 is left, 1 is right.
    pub pan: f32,
    /// Above this (Hz) the air between has swallowed the sound.
    pub cutoff: f32,
}

/// What is heard now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    /// Off, all goes silent (over a few hundredths of a second, so it does not click).
    pub on: bool,
    pub voices: [Voice; VOICES],
    /// The air past the ear: how loud, and how high it reaches (Hz).
    pub wind: f32,
    pub wind_cutoff: f32,
}

/// A sound that plays once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    /// A plane hits something, hard.
    Crash,
    /// A plane touches the ground: 0 is a kiss, 1 is as hard as it can take.
    Bump(f32),
    /// A plane leaves the hand.
    Throw,
    /// A tone (Hz) that starts after a while and lasts (s).
    Beep { hz: f32, after: f32, secs: f32 },
}

impl Cue {
    /// How long it lasts (s).
    fn secs(self) -> f32 {
        match self {
            Cue::Crash => 0.9,
            Cue::Bump(_) => 0.2,
            Cue::Throw => 0.4,
            Cue::Beep { after, secs, .. } => after + secs,
        }
    }
}

/// White noise (xorshift), -1 to 1.
#[derive(Clone, Copy)]
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as i32 as f32 / i32::MAX as f32
    }
}

/// A value that follows what it is told over a few hundredths of a second, in straight lines.
#[derive(Clone, Copy, Default)]
struct Ramp {
    now: f32,
    step: f32,
}

impl Ramp {
    /// Heads for `to` for the next block.
    fn aim(&mut self, to: f32) {
        let to = if to.is_finite() { to } else { 0.0 };
        self.step = (to - self.now) * 0.07 / BLOCK as f32;
    }

    fn next(&mut self) -> f32 {
        self.now += self.step;
        self.now
    }
}

/// How much of the way a one-pole low-pass filter goes to its input each sample.
fn smoothing(cutoff: f32) -> f32 {
    1.0 - (-TAU * cutoff.clamp(20.0, 18_000.0) / RATE as f32).exp()
}

const TABLE: usize = 4096;
/// One turn of a propeller, with two blades and with three: the blades' beat and its overtones,
/// and a little of the turn itself, because no propeller is in perfect balance.
static TURN: LazyLock<[Vec<f32>; 2]> = LazyLock::new(|| {
    [2.0, 3.0].map(|blades: f32| {
        const OVERTONES: [f32; 6] = [1.0, 0.6, 0.42, 0.25, 0.16, 0.08];
        (0..=TABLE)
            .map(|i| {
                let turn = i as f32 / TABLE as f32 * TAU;
                let beat = OVERTONES.iter().enumerate().map(|(k, a)| {
                    let n = (k + 1) as f32;
                    a * (turn * blades * n + 0.7 * n * n).sin()
                });
                (beat.sum::<f32>() + 0.18 * turn.sin()) / 1.6
            })
            .collect()
    })
});

#[derive(Clone, Copy, Default)]
struct RotorState {
    /// How far round it is, 0 to 1.
    turn: f32,
    rps: Ramp,
    gain: Ramp,
    /// The air is never quite steady, and no two motors turn alike.
    drift: f32,
}

#[derive(Clone, Copy, Default)]
struct VoiceState {
    rotors: [RotorState; ROTORS],
    air: Ramp,
    left: Ramp,
    right: Ramp,
    low: f32,
    hiss: f32,
}

struct Playing {
    cue: Cue,
    gain: f32,
    pan: f32,
    /// Samples since it began.
    n: u32,
    phase: f32,
    low: f32,
    crackle: f32,
}

pub struct Synth {
    voices: [VoiceState; VOICES],
    playing: Vec<Playing>,
    noise: Noise,
    master: Ramp,
    wind: Ramp,
    /// The wind's two filters on each side, and its gusts.
    wind_low: [[f32; 2]; 2],
    gust: f32,
}

impl Default for Synth {
    fn default() -> Self {
        let mut noise = Noise(0x9e37_79b9);
        let mut voices = [VoiceState::default(); VOICES];
        for r in voices.iter_mut().flat_map(|v| &mut v.rotors) {
            r.turn = noise.next().abs().fract();
        }
        LazyLock::force(&TURN);
        Self {
            voices,
            playing: Vec::with_capacity(32),
            noise,
            master: Ramp::default(),
            wind: Ramp::default(),
            wind_low: [[0.0; 2]; 2],
            gust: 0.0,
        }
    }
}

/// How much of a sound from `pan` each side gets: the same power wherever it is.
fn sides(pan: f32) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * TAU / 8.0;
    (a.cos(), a.sin())
}

impl Synth {
    pub fn cue(&mut self, cue: Cue, gain: f32, pan: f32) {
        self.playing.push(Playing { cue, gain, pan, n: 0, phase: 0.0, low: 0.0, crackle: 0.0 });
    }

    /// The next block of samples, left and right.
    pub fn block(&mut self, c: &Controls, out: &mut [[f32; 2]; BLOCK]) {
        *out = [[0.0; 2]; BLOCK];
        for (i, (s, v)) in self.voices.iter_mut().zip(&c.voices).enumerate() {
            voice(s, v, i, &mut self.noise, out);
        }

        self.wind.aim(c.wind);
        // Gusts: slow noise, about once a second.
        self.gust += (self.noise.next() * 6.0 - self.gust) * 0.01;
        let gust = (1.0 + self.gust * 0.5).clamp(0.4, 1.8);
        let k = smoothing(c.wind_cutoff);
        for o in out.iter_mut() {
            let g = self.wind.next() * gust;
            for (side, low) in o.iter_mut().zip(&mut self.wind_low) {
                low[0] += (self.noise.next() - low[0]) * k;
                low[1] += (low[0] - low[1]) * k;
                // (The lower the filter, the less it lets through: make up for it.)
                *side += low[1] * g / k.sqrt();
            }
        }

        for p in &mut self.playing {
            let (l, r) = sides(p.pan);
            for o in out.iter_mut() {
                let x = once(p, &mut self.noise) * p.gain;
                o[0] += x * l;
                o[1] += x * r;
            }
        }
        self.playing.retain(|p| p.n < (p.cue.secs() * RATE as f32) as u32);

        self.master.aim(if c.on { 1.0 } else { 0.0 });
        for o in out.iter_mut() {
            let m = self.master.next();
            // Never past full scale, however much there is to hear.
            *o = o.map(|x| (x * m).tanh());
        }
    }
}

/// One plane: its propellers, their wash and the air over it, through the air to the ear.
fn voice(s: &mut VoiceState, v: &Voice, index: usize, noise: &mut Noise, out: &mut [[f32; 2]; BLOCK]) {
    let heard = |g: f32| g.abs() > 1e-5;
    if !v.rotors.iter().any(|r| heard(r.gain)) && !heard(v.air) {
        // Faded out already: nothing to do.
        if !s.rotors.iter().any(|r| heard(r.gain.now)) && !heard(s.air.now) {
            return;
        }
    }
    let table = &TURN[v.three_blades as usize];
    for (k, (r, want)) in s.rotors.iter_mut().zip(&v.rotors).enumerate() {
        r.drift += (noise.next() * 0.05 - r.drift) * 0.004;
        let apart = [0.0, 0.006, -0.005, 0.003][k] + 0.002 * (index % 3) as f32;
        let rps = want.rps * (1.0 + apart + r.drift);
        if !heard(r.gain.now) {
            r.rps.now = if rps.is_finite() { rps } else { 0.0 };
        }
        r.rps.aim(rps);
        r.gain.aim(want.gain);
    }
    s.air.aim(v.air);
    let (l, r) = sides(v.pan);
    s.left.aim(l);
    s.right.aim(r);
    let k = smoothing(v.cutoff);
    for o in out.iter_mut() {
        let (mut x, mut loud) = (0.0, 0.0);
        for r in &mut s.rotors {
            let g = r.gain.next();
            r.turn = (r.turn + r.rps.next() / RATE as f32).rem_euclid(1.0);
            let at = r.turn * TABLE as f32;
            let i = (at as usize).min(TABLE - 1);
            x += g * (table[i] + (table[i + 1] - table[i]) * (at - i as f32));
            loud += g;
        }
        // The wash: noise with its lowest part taken out.
        let white = noise.next();
        s.hiss += (white - s.hiss) * 0.12;
        x += (white - s.hiss) * (0.12 * loud + s.air.next());
        s.low += (x - s.low) * k;
        o[0] += s.low * s.left.next();
        o[1] += s.low * s.right.next();
    }
}

/// The next sample of a sound that plays once.
fn once(p: &mut Playing, noise: &mut Noise) -> f32 {
    let t = p.n as f32 / RATE as f32;
    p.n += 1;
    let tone = |phase: &mut f32, hz: f32| {
        *phase = (*phase + hz / RATE as f32).fract();
        (*phase * TAU).sin()
    };
    match p.cue {
        Cue::Crash => {
            let thump = tone(&mut p.phase, 45.0 + 90.0 * (-t * 18.0).exp()) * (-t * 9.0).exp();
            p.low += (noise.next() - p.low) * 0.25;
            let crunch = p.low * (-t * 11.0).exp();
            // Foam and plywood: bits break for half a second.
            if noise.next() > 1.0 - 0.0022 * (-t * 5.0).exp() {
                p.crackle = 1.0;
            }
            p.crackle *= 0.992;
            0.8 * thump + 1.4 * crunch + 0.7 * p.crackle * noise.next() * (-t * 3.0).exp()
        }
        Cue::Bump(hard) => {
            let hard = hard.clamp(0.0, 1.0);
            p.low += (noise.next() - p.low) * 0.08;
            let thump = tone(&mut p.phase, 70.0 + 50.0 * (-t * 30.0).exp());
            (0.15 + 0.6 * hard) * (thump * (-t * 28.0).exp() + 1.5 * p.low * (-t * 22.0).exp())
        }
        Cue::Throw => {
            // An arm through the air: it swells and dies away.
            let swell = (t / 0.4 * TAU / 2.0).sin().max(0.0);
            p.low += (noise.next() - p.low) * (0.03 + 0.10 * swell);
            0.8 * p.low * swell * swell
        }
        Cue::Beep { hz, after, secs } => {
            let t = t - after;
            if t < 0.0 {
                return 0.0;
            }
            let edge = (t / 0.004).min((secs - t) / 0.012).clamp(0.0, 1.0);
            let s = tone(&mut p.phase, hz);
            0.16 * edge * (s + 0.3 * s * s * s)
        }
    }
}

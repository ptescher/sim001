//! What the view sounds like: the propellers of every plane in the [`Scene`], the wind, crashes,
//! and the beeps that a source asks for. All of it is made in code (see [`synth`]); there are no
//! sound files.
//!
//! Add [`SoundPlugin`] beside the engine's plugin. The planes, the wind and the crashes then come
//! from the scene, heard from the main camera (see [`ear`]). The source adds the rest with
//! [`Sound::cue`], and switches the sound with [`Sound::on`] and [`Sound::held`].

pub mod ear;
pub mod synth;

pub use ear::Props;
pub use synth::Cue;

use bevy::audio::{AddAudioSource, ChannelCount, Decodable, Sample, SampleRate, Source};
use bevy::prelude::*;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use synth::{BLOCK, Controls, RATE, Synth, VOICES};
use visualization_engine::camera::MainCamera;
use visualization_engine::loading::AppState;
use visualization_engine::{EngineSet, Scene};

/// Cues that may wait for the audio thread (with no audio device, nobody ever takes them).
const WAITING: usize = 32;

#[derive(Default)]
pub struct SoundPlugin {
    /// Start with the sound off.
    pub mute: bool,
    /// Work as ever, but play nothing (tests, scripted pictures).
    pub silent: bool,
    /// The aircraft that the pilot flies: the sound is turned up to suit it (see `Props::volume`).
    pub own: Option<Props>,
}

/// The sound, as the pilot and the source control it.
#[derive(Resource, Default)]
pub struct Sound {
    /// The pilot's switch.
    pub on: bool,
    /// Time stands still (a pause): nothing is heard, whatever the switch says.
    pub held: bool,
    /// The propellers of the plane in each slot of the scene, where the source knows them; else
    /// they are those of the plane that the view draws.
    pub props: [Option<Props>; VOICES],
    volume: f32,
    cues: Vec<(Cue, Option<Vec3>)>,
}

impl Sound {
    /// Plays something once: at a point in the world, or in the pilot's ear.
    pub fn cue(&mut self, cue: Cue, at: Option<Vec3>) {
        self.cues.push((cue, at));
    }
}

#[derive(Default)]
struct Wanted {
    controls: Controls,
    /// Each with its loudness and its side.
    cues: Vec<(Cue, f32, f32)>,
}

/// What the game wants to be heard, handed over to the audio thread.
#[derive(Resource, Asset, TypePath, Clone, Default)]
struct Live(Arc<Mutex<Wanted>>);

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        let live = Live::default();
        app.insert_resource(Sound { on: !self.mute, volume: self.own.map_or(1.0, |p| p.volume()), ..default() })
            .insert_resource(live.clone())
            .add_systems(Update, hear.after(EngineSet::Draw));
        if !self.silent {
            app.add_audio_source::<Live>().add_systems(
                Startup,
                move |mut commands: Commands, mut assets: ResMut<Assets<Live>>| {
                    commands.spawn(AudioPlayer(assets.add(live.clone())));
                },
            );
        }
    }
}

fn hear(
    time: Res<Time<Real>>,
    scene: Res<Scene>,
    camera: Query<&Transform, With<MainCamera>>,
    state: Option<Res<State<AppState>>>,
    live: Res<Live>,
    mut sound: ResMut<Sound>,
    mut ear: Local<ear::Ear>,
) {
    let Ok(cam) = camera.single() else { return };
    let from = (cam.translation, cam.rotation);
    let (mut controls, crashes) = ear.listen(&scene, from, &sound.props, sound.volume, time.delta_secs());
    let running = state.is_none_or(|s| *s.get() == AppState::Running);
    controls.on = sound.on && !sound.held && running;
    let cues = std::mem::take(&mut sound.cues);
    let cues = cues.into_iter().chain(crashes.into_iter().map(|(c, at)| (c, Some(at))));
    let mut wanted = live.0.lock().unwrap();
    for (cue, at) in cues {
        // Made while the sound is off, it is gone, not kept for later.
        if controls.on && wanted.cues.len() < WAITING {
            let (gain, pan) = at.map_or((1.0, 0.0), |at| ear::Ear::place(from, at));
            wanted.cues.push((cue, gain, pan));
        }
    }
    wanted.controls = controls;
}

/// The synthesizer as an endless stereo stream.
struct Stream {
    live: Live,
    controls: Controls,
    synth: Synth,
    block: [[f32; 2]; BLOCK],
    /// The next sample of the block, left and right in turn.
    next: usize,
}

impl Iterator for Stream {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.next == 2 * BLOCK {
            // Never wait for the game: if it is writing, go on with what there was.
            if let Ok(mut w) = self.live.0.try_lock() {
                self.controls = w.controls;
                for (cue, gain, pan) in w.cues.drain(..) {
                    self.synth.cue(cue, gain, pan);
                }
            }
            self.synth.block(&self.controls, &mut self.block);
            self.next = 0;
        }
        let x = self.block[self.next / 2][self.next % 2];
        self.next += 1;
        Some(x as Sample)
    }
}

impl Source for Stream {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Decodable for Live {
    type Decoder = Stream;

    fn decoder(&self) -> Stream {
        Stream {
            live: self.clone(),
            controls: Controls::default(),
            synth: Synth::default(),
            block: [[0.0; 2]; BLOCK],
            next: 2 * BLOCK,
        }
    }
}

#[cfg(test)]
mod tests;

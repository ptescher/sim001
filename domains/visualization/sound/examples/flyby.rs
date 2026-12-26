//! Writes what a short flight sounds like, as a WAV file, to listen to without the sim:
//!
//!   cargo run --release -p visualization_sound --example flyby -- flyby.wav
//!
//! First the T1-S Ranger from the pilot box: throttle up in the hand, the throw, two fast passes and a crash.
//! Then the same plane from its nose. Then each of the sim's aircraft flies the same pass, first with the
//! sound turned up to suit it, as in the sim, and at the end all of them at one volume, as they compare.

use bevy::math::{Quat, Vec3};
use visualization_engine::{Pose, Scene};
use visualization_sound::synth::{BLOCK, RATE, Synth, VOICES};
use visualization_sound::{Cue, Props, ear::Ear};

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "flyby.wav".into());
    let mut out: Vec<[f32; 2]> = vec![];
    let dt = BLOCK as f32 / RATE as f32;
    // Each scene: how long it lasts, what is there at a time and from where it is heard, the throw,
    // the aircraft and the volume.
    type At = fn(f32) -> (Pose, Vec3);
    let ids = ["t1s-ranger", "t1s-vtol", "t2-cruza", "seeker3", "air65"];
    let of = |id| Props::named(id).expect("one of the sim's aircraft");
    let mut scenes: Vec<(f32, At, Option<f32>, Props, f32)> =
        vec![(16.0, from_the_field, Some(1.5), of(ids[0]), 1.0), (8.0, from_the_nose, None, of(ids[0]), 1.0)];
    scenes.extend(ids.map(|id| (4.0, pass as At, None, of(id), of(id).volume())));
    scenes.extend(ids.map(|id| (4.0, pass as At, None, of(id), 1.0)));
    for (secs, at, throw, props, volume) in scenes {
        let mut known = [None; VOICES];
        known[0] = Some(props);
        let (mut synth, mut ear, mut block) = (Synth::default(), Ear::default(), [[0.0; 2]; BLOCK]);
        for i in 0..(secs / dt) as usize {
            let t = i as f32 * dt;
            let (pose, from) = at(t);
            let mut scene = Scene::default();
            scene.wind.at_sock = Vec3::X * 3.0;
            scene.vehicles[0] = Some(pose);
            let from = (from, Quat::IDENTITY);
            let (mut controls, crashes) = ear.listen(&scene, from, &known, volume, dt);
            controls.on = t < secs - 0.3;
            for (cue, at) in crashes {
                let (gain, pan) = Ear::place(from, at);
                synth.cue(cue, gain, pan);
            }
            if throw.is_some_and(|when| (when..when + dt).contains(&t)) {
                synth.cue(Cue::Throw, 1.0, 0.0);
            }
            synth.block(&controls, &mut block);
            out.extend(block);
        }
    }
    std::fs::write(&path, wav(&out))?;
    println!("{path}: {:.0} s", out.len() as f32 / RATE as f32);
    Ok(())
}

fn plane(pos: Vec3, spool: f32) -> Pose {
    Pose { pos, spool: vec![spool; 2], deflection: vec![0.0; 4], ..Default::default() }
}

fn from_the_field(t: f32) -> (Pose, Vec3) {
    let ear = Vec3::new(0.0, 1.7, 0.0);
    let pose = if t < 1.5 {
        plane(Vec3::new(0.4, 2.0, -0.4), (t / 1.2).min(0.8))
    } else if t < 13.5 {
        // Out, and past twice, 20 m in front of the pilot.
        let s = t - 1.5;
        let x = 90.0 * (s * std::f32::consts::TAU / 8.0).sin();
        plane(Vec3::new(x, 3.0 + s.min(4.0) * 3.0, -20.0), 0.75)
    } else {
        Pose { crashed: true, ..plane(Vec3::new(15.0, 0.0, -20.0), 0.0) }
    };
    (pose, ear)
}

fn from_the_nose(t: f32) -> (Pose, Vec3) {
    // Speeds up from 10 to 34 m/s as the throttle opens.
    let at = Vec3::new(0.0, 40.0, -(10.0 * t + 1.5 * t * t));
    (plane(at, 0.4 + 0.075 * t), at)
}

/// Past the pilot, 8 m off, at half throttle and then opening up.
fn pass(t: f32) -> (Pose, Vec3) {
    let pos = Vec3::new(-24.0 + 12.0 * t, 3.0, -8.0);
    (Pose { spool: vec![(0.5 + 0.2 * (t - 2.0)).max(0.5); 4], ..plane(pos, 0.0) }, Vec3::new(0.0, 1.7, 0.0))
}

/// 16-bit stereo PCM.
fn wav(samples: &[[f32; 2]]) -> Vec<u8> {
    let bytes = (samples.len() * 4) as u32;
    let mut w = vec![];
    w.extend(b"RIFF");
    w.extend((36 + bytes).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(2u16.to_le_bytes());
    w.extend(RATE.to_le_bytes());
    w.extend((RATE * 4).to_le_bytes());
    w.extend(4u16.to_le_bytes());
    w.extend(16u16.to_le_bytes());
    w.extend(b"data");
    w.extend(bytes.to_le_bytes());
    w.extend(samples.iter().flatten().flat_map(|x| ((x * 32_767.0) as i16).to_le_bytes()));
    w
}

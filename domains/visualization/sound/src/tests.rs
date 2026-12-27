use super::*;
use ear::Ear;
use visualization_engine::Pose;

const DT: f32 = 1.0 / 60.0;
const HERE: (Vec3, Quat) = (Vec3::ZERO, Quat::IDENTITY);

fn ranger(pos: Vec3, spool: f32) -> Pose {
    // (It has lifting surfaces, so it is not a quadcopter.)
    Pose { pos, spool: vec![spool; 2], deflection: vec![0.0; 4], ..default() }
}

fn scene(pose: Pose) -> Scene {
    let mut s = Scene::default();
    s.vehicles[0] = Some(pose);
    s
}

/// What is heard once a plane has flown at `vel` past `pos` for a while.
fn heard(pos: Vec3, vel: Vec3, spool: f32) -> Controls {
    let mut ear = Ear::default();
    (0..=60)
        .map(|i| ear.listen(&scene(ranger(pos + vel * (i - 60) as f32 * DT, spool)), HERE, &[None; VOICES], 1.0, DT).0)
        .last()
        .unwrap()
}

/// Half a second of it, after a moment to fade in.
fn play(c: &Controls, cues: &[Cue]) -> Vec<[f32; 2]> {
    let mut s = Synth::default();
    let mut block = [[0.0; 2]; BLOCK];
    (0..200).for_each(|_| s.block(c, &mut block));
    cues.iter().for_each(|cue| s.cue(*cue, 1.0, 0.0));
    (0..375)
        .flat_map(|_| {
            s.block(c, &mut block);
            block
        })
        .collect()
}

fn level(out: &[[f32; 2]], side: usize) -> f32 {
    (out.iter().map(|o| o[side] * o[side]).sum::<f32>() / out.len() as f32).sqrt()
}

/// How much of the frequency is in it (Goertzel).
fn tone(out: &[[f32; 2]], hz: f32) -> f32 {
    let w = std::f32::consts::TAU * hz / RATE as f32;
    let (mut a, mut b) = (0.0f32, 0.0f32);
    for o in out {
        (a, b) = (o[0] + 2.0 * w.cos() * a - b, a);
    }
    (a * a + b * b - 2.0 * w.cos() * a * b).max(0.0).sqrt() / out.len() as f32
}

#[test]
fn a_propeller_beats_at_the_rate_of_its_blades() {
    let out = play(&heard(Vec3::new(0.0, 0.0, -5.0), Vec3::ZERO, 0.5), &[]);
    // The Ranger: 33,600 rpm at full throttle, two blades.
    let beat = 560.0 * 0.5 * 2.0;
    // (The motors drift a little apart, so look near it.)
    let near = |hz: f32| (-6..=6).map(|k| tone(&out, hz * (1.0 + k as f32 * 0.002))).fold(0.0, f32::max);
    assert!(near(beat) > 5.0 * near(beat * 1.37), "{} against {}", near(beat), near(beat * 1.37));
}

/// The first motor of an aircraft at full throttle, as heard beside it: its turns and its loudness.
fn motor(id: &str, k: usize) -> (f32, f32) {
    let mut props = [None; VOICES];
    props[0] = Props::named(id);
    let pose = Pose { spool: vec![1.0; 4], ..default() };
    let r = Ear::default().listen(&scene(pose), HERE, &props, 1.0, DT).0.voices[0].rotors[k];
    (r.rps, r.gain)
}

#[test]
fn each_aircraft_has_its_own_motors() {
    let ids = ["t2-cruza", "t1s-vtol", "t1s-ranger", "seeker3", "air65"];
    assert!(ids.map(|id| motor(id, 0).0).is_sorted(), "bigger props turn slower");
    let loud = |id| motor(id, 0).1;
    assert!(loud("t2-cruza") > loud("t1s-ranger"));
    assert!(loud("air65") < 0.25 * loud("t1s-ranger"), "a whoop is a quiet thing");
    // The VTOL's tail motor turns slower than those on its wing, and the Ranger has no third one.
    assert!(motor("t1s-vtol", 2).0 < motor("t1s-vtol", 0).0);
    assert_eq!(motor("t1s-ranger", 2), (0.0, 0.0));
}

/// The rates are real ones: they make the thrust that the flight model has with a thrust
/// coefficient that small propellers have.
#[test]
fn the_propellers_turn_as_fast_as_their_thrust_needs() {
    for id in simulation_aircraft::ids() {
        for m in (simulation_aircraft::find(id).unwrap().params)().motors {
            let d = 2.0 * (m.disk_area / std::f32::consts::PI).sqrt();
            let ct = m.static_thrust / (1.225 * m.full_rps.powi(2) * d.powi(4));
            assert!((0.07..0.22).contains(&ct), "{id}: {ct:.2}");
        }
    }
}

#[test]
fn a_flat_battery_sounds_lower() {
    let p = Props::named("air65").unwrap();
    assert!(p.at_voltage(0.8) != p && p.at_voltage(1.0) == p);
    assert!(p.volume() > Props::named("t2-cruza").unwrap().volume());
}

#[test]
fn more_throttle_is_higher_and_louder() {
    let at = |spool| heard(Vec3::new(0.0, 0.0, -5.0), Vec3::ZERO, spool);
    let (slow, fast) = (at(0.3), at(0.9));
    assert!(fast.voices[0].rotors[0].rps > 2.0 * slow.voices[0].rotors[0].rps);
    assert!(level(&play(&fast, &[]), 0) > 2.0 * level(&play(&slow, &[]), 0));
}

#[test]
fn a_far_plane_is_quieter_and_duller() {
    let at = |z: f32| heard(Vec3::new(0.0, 0.0, z), Vec3::ZERO, 0.7);
    let (near, far) = (at(-5.0), at(-150.0));
    assert!(level(&play(&near, &[]), 0) > 5.0 * level(&play(&far, &[]), 0));
    assert!(level(&play(&far, &[]), 0) > 0.0 && far.voices[0].cutoff < near.voices[0].cutoff);
}

#[test]
fn a_plane_sounds_higher_as_it_comes_and_lower_as_it_goes() {
    let at = |vz: f32| heard(Vec3::new(0.0, 0.0, -50.0), Vec3::new(0.0, 0.0, vz), 0.7).voices[0].rotors[0].rps;
    let still = at(0.0);
    assert!((at(30.0) / still - 343.0 / 313.0).abs() < 0.01, "coming");
    assert!((at(-30.0) / still - 343.0 / 373.0).abs() < 0.01, "going");
}

#[test]
fn a_plane_on_the_right_is_heard_on_the_right() {
    let out = play(&heard(Vec3::new(20.0, 0.0, -5.0), Vec3::ZERO, 0.7), &[]);
    assert!(level(&out, 1) > 2.0 * level(&out, 0));
}

/// In the nose the ear goes with the plane: no Doppler, and the air is loud.
#[test]
fn on_board_the_air_rushes_past() {
    let mut ear = Ear::default();
    let mut fly = |v: f32| {
        let at = |i: i32| Vec3::new(0.0, 50.0, -v * i as f32 * DT);
        (0..90)
            .map(|i| ear.listen(&scene(ranger(at(i), 0.7)), (at(i), Quat::IDENTITY), &[None; VOICES], 1.0, DT).0)
            .last()
            .unwrap()
    };
    let (slow, fast) = (fly(8.0), fly(30.0));
    assert!(fast.wind > 4.0 * slow.wind, "{} against {}", fast.wind, slow.wind);
    assert!((fast.voices[0].rotors[0].rps / slow.voices[0].rotors[0].rps - 1.0).abs() < 0.01);
}

/// A reset puts the plane somewhere else at once: that is no speed.
#[test]
fn a_jump_makes_no_doppler() {
    let mut ear = Ear::default();
    let mut at = |z: f32| ear.listen(&scene(ranger(Vec3::new(0.0, 0.0, z), 0.7)), HERE, &[None; VOICES], 1.0, DT).0;
    at(-300.0);
    let still = at(-300.0).voices[0].rotors[0].rps;
    assert_eq!(at(-2.0).voices[0].rotors[0].rps, still);
}

#[test]
fn a_crash_is_heard_once_and_stops_the_propellers() {
    let mut ear = Ear::default();
    let mut frame =
        |crashed| ear.listen(&scene(Pose { crashed, ..ranger(Vec3::Z, 0.7) }), HERE, &[None; VOICES], 1.0, DT);
    assert!(frame(false).1.is_empty());
    let (c, cues) = frame(true);
    assert_eq!(cues, [(Cue::Crash, Vec3::Z)]);
    assert!(c.voices[0].rotors.iter().all(|r| r.gain == 0.0));
    assert!(frame(true).1.is_empty(), "it lies there");
    // Whoever comes to watch later does not hear it.
    assert!(
        Ear::default().listen(&scene(Pose { crashed: true, ..default() }), HERE, &[None; VOICES], 1.0, DT).1.is_empty()
    );
}

#[test]
fn every_cue_is_heard_and_ends() {
    let quiet = Controls { on: true, ..default() };
    for cue in [Cue::Crash, Cue::Bump(0.5), Cue::Throw, Cue::Beep { hz: 880.0, after: 0.0, secs: 0.1 }] {
        assert!(level(&play(&quiet, &[cue]), 0) > 0.003, "{cue:?}");
        let mut s = Synth::default();
        s.cue(cue, 1.0, 0.0);
        let mut block = [[0.0; 2]; BLOCK];
        (0..RATE as usize / BLOCK + 1).for_each(|_| s.block(&quiet, &mut block));
        assert_eq!(block, [[0.0; 2]; BLOCK], "{cue:?} is over after a second");
    }
}

#[test]
fn off_is_silent() {
    let c = Controls { on: false, ..heard(Vec3::new(0.0, 0.0, -2.0), Vec3::ZERO, 1.0) };
    assert!(level(&play(&c, &[Cue::Crash]), 0) < 1e-5);
}

/// Ten planes at the ear in a storm, crashing, and numbers that are not numbers: never past full
/// scale, and never silent for good.
#[test]
fn it_never_blows_up() {
    let mut s = Scene::default();
    for v in &mut s.vehicles {
        *v = Some(ranger(Vec3::X, 1.0));
    }
    s.wind.at_sock = Vec3::X * 90.0;
    let mut c = Ear::default().listen(&s, HERE, &[None; VOICES], 1.0, DT).0;
    let ok = |out: &[[f32; 2]]| out.iter().flatten().all(|x| x.is_finite() && x.abs() <= 1.0);
    assert!(ok(&play(&c, &[Cue::Crash; 20])));
    let good = c;
    (c.voices[0].rotors[0].rps, c.voices[1].air, c.wind) = (f32::NAN, f32::INFINITY, f32::NAN);
    let mut synth = Synth::default();
    let mut block = [[0.0; 2]; BLOCK];
    for c in [&c, &good] {
        (0..200).for_each(|_| synth.block(c, &mut block));
        assert!(ok(&block) && level(&block, 0) > 0.0);
    }
}

/// The audio thread takes the controls and the cues that the game leaves for it.
#[test]
fn the_stream_gives_what_the_game_wants() {
    let live = Live::default();
    let mut stream = live.decoder();
    assert!(stream.by_ref().take(9600).all(|x| x == 0.0), "nothing yet");
    live.0.lock().unwrap().controls = heard(Vec3::new(0.0, 0.0, -3.0), Vec3::ZERO, 0.8);
    live.0.lock().unwrap().cues.push((Cue::Crash, 1.0, 0.0));
    let out: Vec<Sample> = stream.by_ref().take(9600).collect();
    assert!(out.iter().any(|x| x.abs() > 0.05));
    assert!(live.0.lock().unwrap().cues.is_empty(), "taken");
}

/// These wait on the clock, on a connection or on a program: CI leaves them out (`--skip real_time::`).
mod real_time {
    use super::*;

    /// The whole way through Bevy to the sound card, with nothing to hear. Not in CI, which has none:
    /// `cargo test -p visualization_sound -- --ignored`.
    #[test]
    #[ignore = "needs a sound card"]
    fn the_sound_card_plays_the_stream() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), bevy::audio::AudioPlugin::default()))
            .init_resource::<Scene>()
            .add_plugins(SoundPlugin::default());
        app.world_mut().spawn((MainCamera, Transform::default()));
        app.update();
        let live = app.world().resource::<Live>().0.clone();
        live.lock().unwrap().cues.push((Cue::Crash, 0.0, 0.0));
        let began = std::time::Instant::now();
        while !live.lock().unwrap().cues.is_empty() {
            assert!(began.elapsed() < Duration::from_secs(5), "the audio thread never took the cue");
            app.update();
            std::thread::sleep(Duration::from_millis(16));
        }
        assert_eq!(app.world_mut().query::<&AudioSink>().iter(app.world()).count(), 1);
    }
}

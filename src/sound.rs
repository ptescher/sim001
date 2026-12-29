//! What the sim adds to the sound of the view (`visualization_sound`): the pilot's switch (O), the
//! pause, and what only the sim knows: the throw, a landing, the beeps of the motors' speed
//! controllers, the radio's battery warning, the whoop's beeper and the calls of the games.

use crate::input::{Action, PilotInput};
use crate::sim::SimCore;
use crate::{SharedSim, betaflight};
use bevy::prelude::*;
use recreation_games::Clock;
use simulation_physics::Phase;
use visualization_sound::{Cue, Props, Sound};

/// The battery warning comes back after this long (s), and the beeper's beeps after this.
const WARN_EVERY: f32 = 4.0;
const BEEP_EVERY: f32 = 0.35;
/// A landing plane bounces and scrapes: one bump at a time (s).
const BUMP_EVERY: f32 = 0.25;
/// Cells below this (V), with the motors on, are low (as the HUD has it).
pub const LOW_CELL: f32 = 3.45;

/// What of the sim makes a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Now {
    phase: Phase,
    on_ground: bool,
    /// How fast it goes down (m/s).
    sink: f32,
    pos: Vec3,
    armed: bool,
    low_battery: bool,
    beeper: bool,
    clock: Option<Clock>,
    laps: u32,
    cuts: u32,
    /// It is you, in a game of tag.
    it: bool,
}

/// The propellers of a plane, on its battery as it is now.
fn props(p: &simulation_aircraft::AircraftParams, s: &simulation_physics::FlightState) -> Option<Props> {
    Some(Props::of(p).at_voltage(s.voltage / (4.2 * p.battery_cells)))
}

impl Now {
    fn of(c: &SimCore, beeper: bool) -> Self {
        let (s, game) = (&c.domain.state, c.domain.game.as_ref());
        Self {
            phase: s.phase,
            on_ground: s.on_ground,
            sink: -s.vel.y,
            pos: s.pos,
            armed: c.domain.armed || c.ap.vehicle().is_some_and(|(armed, _)| armed),
            low_battery: s.voltage / c.params.battery_cells < LOW_CELL && s.current > 1.0,
            beeper,
            clock: game.map(|g| g.clock),
            laps: game.map_or(0, |g| g.your_laps()),
            cuts: game.map_or(0, |g| g.your_cuts()),
            it: game.and_then(|g| g.chaser()) == Some(0),
        }
    }
}

/// What the last frame was like, and how long ago the sounds that repeat were made.
#[derive(Default)]
pub struct Heard {
    last: Option<Now>,
    since_warning: f32,
    since_beep: f32,
    since_bump: f32,
}

fn beep(hz: f32, after: f32, secs: f32) -> Cue {
    Cue::Beep { hz, after, secs }
}

impl Heard {
    /// What is heard because of what changed since the last frame, and where (`None`: in the
    /// pilot's ear, from the radio or the referee).
    fn notice(&mut self, now: Now, dt: f32) -> Vec<(Cue, Option<Vec3>)> {
        self.since_warning += dt;
        self.since_beep += dt;
        self.since_bump += dt;
        let Some(was) = self.last.replace(now) else { return vec![] };
        let mut out = vec![];
        let plane = Some(now.pos);
        if was.phase == Phase::Held && now.phase == Phase::Launching {
            out.push((Cue::Throw, plane));
        }
        // (The ground has stopped it by now: it hit with the speed of the frame before.)
        let flew = was.phase == Phase::Flying && !was.on_ground;
        if flew && now.phase == Phase::Flying && now.on_ground && was.sink > 0.3 && self.since_bump > BUMP_EVERY {
            out.push((Cue::Bump((was.sink / 4.0).min(1.0)), plane));
            self.since_bump = 0.0;
        }
        // As the motors of a real one sing it: up when they are armed, down when they are not.
        if now.armed != was.armed {
            let notes = if now.armed { [1046.0, 1318.0, 1568.0] } else { [1568.0, 1318.0, 1046.0] };
            out.extend(notes.iter().zip(0..).map(|(hz, i)| (beep(*hz, i as f32 * 0.11, 0.09), plane)));
        }
        if now.beeper && self.since_beep > BEEP_EVERY {
            out.push((beep(2700.0, 0.0, 0.16), plane));
            self.since_beep = 0.0;
        }
        if now.low_battery && self.since_warning > WARN_EVERY {
            out.extend([0.0, 0.18].map(|t| (beep(1760.0, t, 0.1), None)));
            self.since_warning = 0.0;
        }
        out.extend(calls(&was, &now).into_iter().map(|c| (c, None)));
        out
    }
}

/// The referee: the countdown, GO, and what happens to you in the game.
fn calls(was: &Now, now: &Now) -> Vec<Cue> {
    let mut out = vec![];
    match (was.clock, now.clock) {
        (Some(before), Some(Clock::CountingDown { left })) => {
            let second = |l: f32| l.ceil() as i32;
            let ticked = !matches!(before, Clock::CountingDown { left: l } if second(l) == second(left));
            if ticked && left > 0.0 {
                out.push(beep(880.0, 0.0, 0.12));
            }
        }
        (Some(Clock::CountingDown { .. }), Some(Clock::Running { .. })) => out.push(beep(1760.0, 0.0, 0.5)),
        (Some(Clock::Running { .. }), Some(Clock::Stopped { .. })) => {
            out.extend([(1320.0, 0.0, 0.15), (990.0, 0.17, 0.15), (660.0, 0.34, 0.4)].map(|(h, a, s)| beep(h, a, s)));
        }
        _ => {}
    }
    // (Only while a game goes on: with a new one, it is all back to the start.)
    if matches!((was.clock, now.clock), (Some(Clock::Running { .. }), Some(Clock::Running { .. }))) {
        if now.laps > was.laps {
            out.extend([beep(1320.0, 0.0, 0.1), beep(1760.0, 0.12, 0.2)]);
        }
        if now.cuts > was.cuts {
            out.push(beep(220.0, 0.0, 0.5));
        }
        match (was.it, now.it) {
            (false, true) => out.extend([beep(660.0, 0.0, 0.12), beep(440.0, 0.14, 0.25)]),
            (true, false) => out.extend([beep(880.0, 0.0, 0.12), beep(1175.0, 0.14, 0.25)]),
            _ => {}
        }
    }
    out
}

pub fn sim_sounds(
    time: Res<Time>,
    sim: Res<SharedSim>,
    mut input: ResMut<PilotInput>,
    mut sound: ResMut<Sound>,
    mut heard: Local<Heard>,
) {
    if input.has(Action::Sound) {
        sound.on = !sound.on;
        input.notice = if sound.on { "Sound on" } else { "Sound off (O)" }.into();
    }
    let c = sim.0.lock().unwrap();
    sound.held = c.domain.paused;
    let beeper = c.params.betaflight.is_some() && input.radio_aux.is_some_and(|a| betaflight::beeper(a.ch8));
    let now = Now::of(&c, beeper);
    // The planes, in the slots that `publish_scene` draws them in.
    sound.props = Default::default();
    sound.props[0] = props(&c.params, &c.domain.state);
    for (i, slot) in sound.props.iter_mut().enumerate().skip(1) {
        *slot = match &c.domain.game {
            Some(g) => g.opponents.get(i - 1).and_then(|o| props(g.opponent_params(), &o.state)),
            None => c.domain.parked.get(i - 1).and_then(|s| props(&c.params, s)),
        };
    }
    drop(c);
    for (cue, at) in heard.notice(now, time.delta_secs()) {
        sound.cue(cue, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn flying() -> Now {
        let c = SimCore::new((simulation_aircraft::find("t1s-ranger").unwrap().params)(), vec![], false, 9002);
        Now { phase: Phase::Flying, ..Now::of(&c, false) }
    }

    /// The cues of a change from one frame to the next.
    fn change(was: Now, now: Now) -> Vec<Cue> {
        let mut h = Heard { since_bump: 1.0, ..default() };
        assert!(h.notice(was, DT).is_empty(), "the first frame is no news");
        h.notice(now, DT).into_iter().map(|(c, _)| c).collect()
    }

    #[test]
    fn nothing_new_is_silent() {
        assert!(change(flying(), flying()).is_empty());
    }

    #[test]
    fn a_landing_bumps_as_hard_as_it_comes_down() {
        let down = |sink| change(Now { sink, ..flying() }, Now { on_ground: true, sink: 0.0, ..flying() });
        assert_eq!(down(0.1), []);
        assert_eq!(down(1.0), [Cue::Bump(0.25)]);
        assert_eq!(down(2.0), [Cue::Bump(0.5)]);
    }

    #[test]
    fn a_throw_is_heard_but_a_reset_is_not() {
        let held = Now { phase: Phase::Held, ..flying() };
        assert_eq!(change(held, Now { phase: Phase::Launching, ..flying() }), [Cue::Throw]);
        assert_eq!(change(flying(), held), []);
    }

    #[test]
    fn the_motors_sing_up_armed_and_down_disarmed() {
        let armed = Now { armed: true, ..flying() };
        let hz = |cues: Vec<Cue>| cues.iter().map(|c| if let Cue::Beep { hz, .. } = c { *hz } else { 0.0 }).collect();
        let (up, down): (Vec<f32>, Vec<f32>) = (hz(change(flying(), armed)), hz(change(armed, flying())));
        assert!(up.is_sorted() && up.len() == 3 && down.iter().rev().is_sorted() && down.len() == 3);
    }

    /// Five beeps count down, and a long high one says GO.
    #[test]
    fn a_countdown_beeps_each_second_and_go_is_long() {
        let mut h = Heard::default();
        let mut cues = vec![];
        let mut at = |clock| cues.extend(h.notice(Now { clock: Some(clock), ..flying() }, DT));
        at(Clock::Waiting);
        (0..300).for_each(|i| at(Clock::CountingDown { left: 5.0 - i as f32 * DT }));
        (0..60).for_each(|i| at(Clock::Running { time: i as f32 * DT }));
        assert_eq!(cues.len(), 6, "{cues:?}");
        assert!(cues[..5].iter().all(|c| c.0 == beep(880.0, 0.0, 0.12)));
        assert_eq!(cues[5].0, beep(1760.0, 0.0, 0.5));
    }

    #[test]
    fn the_battery_warning_does_not_nag() {
        let mut h = Heard { since_warning: WARN_EVERY, ..default() };
        let low = Now { low_battery: true, ..flying() };
        let n: usize = (0..600).map(|_| h.notice(low, DT).len()).sum();
        assert_eq!(n, 6, "ten seconds: three warnings of two beeps");
    }

    #[test]
    fn a_new_game_makes_no_calls_about_the_old_one() {
        let race = Now { clock: Some(Clock::Running { time: 9.0 }), laps: 2, cuts: 1, ..flying() };
        assert_eq!(change(race, Now { laps: 3, ..race }).len(), 2, "a lap");
        assert_eq!(change(race, Now { cuts: 2, ..race }).len(), 1, "a cut");
        assert_eq!(change(race, Now { clock: Some(Clock::Waiting), laps: 0, cuts: 0, ..race }), []);
    }
}

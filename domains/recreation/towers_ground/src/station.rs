//! A seat as the ground station of its team (the commander app's, and a computer commander's) (plans/unified-link.md): it puts its drones in AGENT
//! mode and sends each one its plan, its standing order and the traffic as MAVLink, through the air
//! in front of the drone, as the ground station of a real drone does. The game server only plays
//! the world; the app tells the drones what to do from what its team knows (the map) and from the
//! orders that the commander gave.

use crate::map::{self, OwnReport, Seen};
use crate::seat::{Seat, Status};
use crate::{AGENT_MODE, Ground, QLOITER_MODE, Situation, Transport, drone_name, sitl_home};
use glam::Vec2;
use recreation_towers::{Game, Order, Phase, Rules};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How often the ground looks (wall time).
const LOOK_EVERY: Duration = Duration::from_millis(20);
/// ArduPlane's FBWA, the mode of a drone that has taken off and waits for AGENT.
const FBWA_MODE: u32 = 5;
/// A drone in FBWA flies on the wing at this speed (m/s) or more: it is past the transition (the
/// server's take-off counts the transition done at 15 m/s of airspeed).
const WING_SPEED: f32 = 15.0;
/// A drone is taken to have flown on in a straight line this long (s of the game) since it reported.
const DEAD_RECKONING: f32 = 1.5;

/// The drones' time as the app can know it: the time of the last map, and the rate at which that time
/// runs (a game sped up runs ahead of the clock on the wall).
struct Clock {
    map_time: f32,
    at: Instant,
    rate: f64,
    last: f64,
}

impl Clock {
    fn new() -> Clock {
        Clock { map_time: f32::NEG_INFINITY, at: Instant::now(), rate: 1.0, last: 0.0 }
    }

    /// Game seconds to a wall second.
    fn rate(&self) -> f64 {
        self.rate
    }

    /// The time now, given the time of the latest map.
    fn now(&mut self, map_time: f32) -> f64 {
        if map_time != self.map_time {
            let wall = self.at.elapsed().as_secs_f64();
            if self.map_time.is_finite() && wall > 0.05 && map_time > self.map_time {
                let rate = (map_time - self.map_time) as f64 / wall;
                self.rate = (0.7 * self.rate + 0.3 * rate).clamp(0.5, 20.0);
            }
            (self.map_time, self.at) = (map_time, Instant::now());
        }
        // Never ahead of the next map by more than a wall second (a game sped up sends a map every
        // few game seconds: a cap in game time would stall the plans between maps), and never back.
        let now = self.map_time as f64 + self.at.elapsed().as_secs_f64().min(1.0) * self.rate;
        self.last = self.last.max(now);
        self.last
    }
}

/// What the stations of a game report for the server's log: how the drones went into AGENT mode,
/// and what each said last. Shared by the stations of a game (a seat that is given up and taken
/// again makes a new ground: the counts keep the most).
#[derive(Default)]
pub struct Tally {
    /// Drones that have been in AGENT mode, by team.
    pub in_agent: [AtomicUsize; 2],
    /// Commands that the drones refused, by team.
    pub refused: [AtomicUsize; 2],
    /// Proposals that the advisors of the commanders made, and the ones a commander took, by team.
    pub proposals: [AtomicUsize; 2],
    pub taken: [AtomicUsize; 2],
    /// A line about each drone of the game, by number in the game.
    pub lines: Mutex<Vec<String>>,
    /// What each drone's executor last reported, by number in the game, at every look of its
    /// station: `AG_PLAN`, `AG_ENV` (steps the envelope intervened) and `AG_FALL`; -1 for none.
    /// The server's track dump of a crash reads it.
    pub status: Mutex<Vec<[i32; 3]>>,
    /// Looks of a station at a drone that a person flies: how many had its telemetry (a report
    /// under 3 s old: it is on the team's map), and how many found it in AGENT mode more than 5 s
    /// (wall) after the pilot took it (it should never be). By team.
    pub piloted_mapped: [AtomicUsize; 2],
    pub piloted_in_agent: [AtomicUsize; 2],
    /// Warnings of the stations, by team.
    pub warnings: Mutex<[Vec<String>; 2]>,
}

impl Tally {
    pub fn in_agent(&self) -> usize {
        self.in_agent.iter().map(|n| n.load(Ordering::SeqCst)).sum()
    }

    pub fn proposals(&self) -> usize {
        self.proposals.iter().map(|n| n.load(Ordering::SeqCst)).sum()
    }

    pub fn taken(&self) -> usize {
        self.taken.iter().map(|n| n.load(Ordering::SeqCst)).sum()
    }

    pub fn piloted_mapped(&self) -> usize {
        self.piloted_mapped.iter().map(|n| n.load(Ordering::SeqCst)).sum()
    }

    pub fn piloted_in_agent(&self) -> usize {
        self.piloted_in_agent.iter().map(|n| n.load(Ordering::SeqCst)).sum()
    }

    pub fn refused(&self) -> usize {
        self.refused.iter().map(|n| n.load(Ordering::SeqCst)).sum()
    }

    pub fn warnings(&self) -> Vec<String> {
        self.warnings.lock().unwrap().iter().flatten().cloned().collect()
    }
}

/// Starts the ground of the seat's team, on a thread of its own, for as long as the seat commands
/// (until [`Seat::stop`]). `tally`, if given, is told what the ground does.
pub fn start(seat: Arc<Seat>, host: String, tally: Option<Arc<Tally>>) {
    std::thread::Builder::new()
        .name("station".into())
        .spawn(move || run(&seat, &host, tally.as_deref()))
        .expect("the station thread");
}

/// What the ground flies: its connection, for one set of air ports.
struct Flying {
    air: Vec<u16>,
    ground: Ground,
    game: Game,
    rules: Rules,
    first: usize,
    clock: Clock,
    home: (f64, f64, f32),
    /// Since when a person has flown each drone of the team (wall time).
    piloted_since: Vec<Option<Instant>>,
}

/// Whether the ground flies a drone: it has taken off and is past the transition. A drone that a
/// person flies is left alone whatever its mode (the ground does not put it in AGENT or send it
/// plans) and its telemetry still comes down. In FBWA with the transition done (fast enough to
/// fly), or already in AGENT or QLOITER: AGENT asked for in the middle of the transition stalls the drone.
fn on_the_wing(piloted: bool, up: bool, mode: Option<u32>, speed: f32) -> bool {
    !piloted
        && up
        && match mode {
            Some(FBWA_MODE) => speed >= WING_SPEED,
            Some(m) => [AGENT_MODE, QLOITER_MODE].contains(&m),
            None => false,
        }
}

fn run(seat: &Seat, host: &str, tally: Option<&Tally>) {
    let mut flying: Option<Flying> = None;
    let mut next_note = Instant::now();
    loop {
        std::thread::sleep(LOOK_EVERY);
        if seat.stopped() {
            return;
        }
        let (status, rules, umpire, sites, air, orders, piloted) = {
            let s = seat.state();
            (s.status.clone(), s.rules, s.umpire, s.sites.clone(), s.air.clone(), s.orders.clone(), s.piloted.clone())
        };
        let (Status::Seated(join), Some(rules), Some(umpire), Some(sites)) = (status, rules, umpire, sites) else {
            flying = None;
            seat.flown.store(0, Ordering::SeqCst);
            continue;
        };
        let Some(team) = join.commands() else {
            flying = None;
            seat.flown.store(0, Ordering::SeqCst);
            continue;
        };
        if air.len() != rules.drones {
            continue;
        }
        if flying.as_ref().is_none_or(|f| f.air != air) {
            // A new game, or the first look: connect to the drones through the air.
            let n = rules.drones;
            let first = team.index() * n;
            let names: Vec<String> = (0..2 * n).map(|i| drone_name(&rules, i)).collect();
            let indices: Vec<usize> = (first..first + n).collect();
            // Light drones have no wing for AGENT to fly: the world's radio flies them, in QLOITER.
            let modes: Vec<u32> = (0..n)
                .map(|k| if rules.class(k) == recreation_towers::Class::Light { QLOITER_MODE } else { AGENT_MODE })
                .collect();
            let transport = Transport::Tcp { host: host.to_string(), ports: air.clone() };
            let ground = Ground::connect(&transport, &names, &indices, &modes, sitl_home());
            flying = Some(Flying {
                air,
                ground,
                game: Game::new(rules),
                rules,
                first,
                clock: Clock::new(),
                home: sitl_home(),
                piloted_since: vec![None; n],
            });
        }
        let f = flying.as_mut().expect("a ground");
        let n = f.rules.drones;
        // The map: the umpire's word and the reports of the sites, plus what the drones report of
        // themselves and of the enemy in their telemetry.
        let rate = f.clock.rate() as f32;
        let (mut own, mut seen) = (vec![None; n], vec![]);
        for (k, report) in own.iter_mut().enumerate() {
            let (position, sightings) = f.ground.telemetry(k);
            *report = position.map(|p| {
                let (north, east) = cognition_plan::to_local(f.home.0, f.home.1, p.lat, p.lon);
                let vel = Vec2::new(p.vel[0], p.vel[1]);
                let age = p.heard.elapsed().as_secs_f32() * rate;
                let reported = Vec2::new(north, east);
                OwnReport {
                    // Where the drone has got to since it reported (it flies on): a plan from the
                    // report's place would put the drone's entry to a tower, and its lane, behind it.
                    at: reported + vel * age.min(DEAD_RECKONING),
                    // Its telemetry's height is above its home; the game's is above the ground.
                    alt: crate::above_ground(&f.game, f.first + k, p.alt, reported),
                    vel,
                    age,
                }
            });
            seen.extend(sightings.iter().map(|s| {
                let (north, east) = cognition_plan::to_local(f.home.0, f.home.1, s.lat, s.lon);
                let at = Vec2::new(north, east);
                Seen {
                    enemy: s.enemy,
                    at,
                    // Above SITL's home, the middle of the field; the game's is above the ground.
                    alt: s.alt_amsl - f.home.2 - f.game.map.ground_height(at),
                    vel: Vec2::new(s.speed * s.heading.to_radians().cos(), s.speed * s.heading.to_radians().sin()),
                    age: s.heard.elapsed().as_secs_f32() * rate,
                }
            }));
        }
        let view = map::build(&umpire, &sites, &own, &seen, &orders, &f.rules);
        for (k, report) in own.iter().enumerate() {
            if !piloted.contains(&k) {
                f.piloted_since[k] = None;
                continue;
            }
            let since = *f.piloted_since[k].get_or_insert_with(Instant::now);
            if let Some(t) = tally {
                let ti = team.index();
                if report.as_ref().is_some_and(|r| r.age < 3.0) {
                    t.piloted_mapped[ti].fetch_add(1, Ordering::SeqCst);
                }
                if since.elapsed() > Duration::from_secs(5) && f.ground.mode_of(k) == Some(AGENT_MODE) {
                    t.piloted_in_agent[ti].fetch_add(1, Ordering::SeqCst);
                }
            }
        }
        // The picture the ground plans from is the map: the drones where the team has them.
        for d in &view.drones {
            let g = &mut f.game.drones[f.first + d.k];
            (g.at, g.alt, g.vel, g.phase) = (d.at, d.alt, d.vel, d.phase);
        }
        let enemy_first = if team.index() == 0 { n } else { 0 };
        for g in &mut f.game.drones[enemy_first..enemy_first + n] {
            g.phase = Phase::Ground;
        }
        for e in view.enemies.iter().filter(|e| e.seen) {
            let g = &mut f.game.drones[enemy_first + e.k];
            (g.at, g.alt, g.vel, g.phase) = (e.at, e.alt, e.vel, Phase::Flying);
        }
        let mut given = vec![(Some(Order::Home), false); 2 * n];
        for (k, o) in orders.iter().enumerate().take(n) {
            if o.0.is_some() {
                given[f.first + k] = *o;
            }
        }
        let wing: Vec<bool> = (0..2 * n)
            .map(|i| {
                let Some(k) = i.checked_sub(f.first).filter(|&k| k < n) else { return false };
                let d = &view.drones[k];
                on_the_wing(piloted.contains(&k), d.phase == Phase::Flying, f.ground.mode_of(k), d.vel.length())
            })
            .collect();
        let situation = Situation {
            now: f.clock.now(view.time),
            game: &f.game,
            orders: &given.iter().map(|o| o.0).collect::<Vec<_>>(),
            lows: &given.iter().map(|o| o.1).collect::<Vec<_>>(),
            standing: &vec![None; 2 * n],
            wing,
        };
        f.ground.tick(&situation);
        seat.flown.store(f.ground.agent_drones(), Ordering::SeqCst);
        seat.heard.store(f.ground.position_reports() as usize, Ordering::SeqCst);
        if let Some(t) = tally {
            let ti = team.index();
            t.in_agent[ti].fetch_max(f.ground.agent_drones(), Ordering::SeqCst);
            t.refused[ti].fetch_max(f.ground.results().1 as usize, Ordering::SeqCst);
            {
                let mut status = t.status.lock().unwrap();
                status.resize(2 * n, [-1; 3]);
                for k in 0..n {
                    status[f.first + k] = f.ground.status_of(f.first + k);
                }
            }
            if next_note.elapsed() >= Duration::from_secs(1) {
                next_note = Instant::now();
                let mut lines = t.lines.lock().unwrap();
                lines.resize(2 * n, String::new());
                for k in 0..n {
                    lines[f.first + k] =
                        f.ground.describe(f.first + k) + if piloted.contains(&k) { " [PILOTED]" } else { "" };
                }
                t.warnings.lock().unwrap()[ti] = f.ground.verdict();
            }
        }
        seat.state().view = Some(view);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_station_leaves_a_drone_that_a_person_flies_alone_in_any_mode() {
        for mode in [Some(FBWA_MODE), Some(AGENT_MODE), Some(QLOITER_MODE), None] {
            assert!(!on_the_wing(true, true, mode, 25.0), "{mode:?}");
        }
    }

    #[test]
    fn the_station_takes_a_drone_when_it_is_past_the_transition_and_the_pilot_has_gone() {
        assert!(on_the_wing(false, true, Some(FBWA_MODE), 20.0), "fast in FBWA");
        assert!(!on_the_wing(false, true, Some(FBWA_MODE), 5.0), "still in the transition");
        assert!(on_the_wing(false, true, Some(AGENT_MODE), 5.0));
        assert!(!on_the_wing(false, false, Some(AGENT_MODE), 20.0), "on the ground");
    }
}

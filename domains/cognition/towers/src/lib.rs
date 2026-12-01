//! The fast Towers arena: two captains play a seeded game of Towers (`recreation_towers`) with no
//! window, no SITL and no server, in milliseconds. The referee, the vision and the fog are the
//! game's own; each captain sees only `Game::view(team)`. The drones fly their orders on their own,
//! as the server's plans make them fly (see [`Flyer`]).
//!
//! A game is played by a roster ([`Roster`]): a [`Command`] for each team, which turns the team's
//! view into orders, and a [`Unit`] for each drone, which flies on what the drone has on board
//! (`recreation_towers::actors`). A [`Captain`] is the two together, as one object that is the
//! team's commander and makes each drone's unit: a `Commander` in this process, or one in a process
//! of its own ([`SeatProcess`]), so that two captains with different code can play each other.

mod autonomy;
mod edge;
mod formation;
mod tactics;

pub use autonomy::{
    After, Autonomy, Chain, Comparison, Failsafe, Persist, Prepared, Surface, Timed, compare, compare_captains,
    compare_with,
};
pub use edge::{Edge, EdgeUnit, Edged, FinishThenReturn, Keep, Outnumbered, compare_edge};
pub use formation::{Formation, Genome, Loaded, Make, Post, formations, mixes, set_rule};
pub use tactics::Tactician;

use glam::Vec2;
// Where a drone circles and how high: the game's own numbers, as the server flies them.
use recreation_towers::Commander;
use recreation_towers::flight::{ORBIT_RADIUS, low_height, orbit_height};
use recreation_towers::{
    Advise, Autopilot, Command, CommanderTuning, Directive, Game, Instruction, OnBoard, Order, Outcome, Phase, Queued,
    Rules, Standing, Team, TeamView, Unit,
};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

/// The arena's step (s), and how often each captain decides (s).
const DT: f32 = 0.1;
const DECIDE_EVERY: f32 = 1.0;
/// The take-off: each drone climbs at this rate (m/s) to this height (m), then flies; the drones of
/// a team leave this many seconds apart.
const CLIMB_RATE: f32 = 3.0;
const TAKEOFF_HEIGHT: f32 = 15.0;
const TAKEOFF_APART: f32 = 2.0;
/// A T1-S in AGENT mode: about this airspeed (m/s), a bank of at most 50°, and a climb or sink of
/// at most this (m/s).
const CRUISE: f32 = 16.0;
/// A hunter's speed when it intercepts (m/s): faster than any drone cruises.
const SPRINT: f32 = 22.0;
const BANK: f32 = 50.0 * std::f32::consts::PI / 180.0;
const VERTICAL: f32 = 3.0;
const G: f32 = 9.81;
/// The most wind (m/s), and the delay (s) of an order before the drone flies it, per seed.
const WIND_MAX: f32 = 5.0;
const DELAY: (f32, f32) = (0.3, 2.0);

/// A team's commander and the brain of each of its drones, as one object. It splits into a
/// [`Command`] (see [`Directing`]) and a [`Unit`] for each drone ([`Captain::unit`]): nothing but the
/// unit's own state goes on board.
pub trait Captain {
    /// The orders for the team's drones: `(drone, order)` for each.
    fn decide(&mut self, view: &TeamView) -> Result<Vec<(usize, Order)>, String>;

    /// The team's loadout for a game by `rules`, chosen before it starts: the rules' squad unless
    /// the captain says otherwise.
    fn loadout(&mut self, rules: &Rules) -> recreation_towers::Loadout {
        recreation_towers::Loadout::squad(rules)
    }

    /// Which of the drones given `orders` just now go loud or quiet with them (v4): `(drone, posture)`.
    /// None, unless the captain says so.
    fn posture(&mut self, _view: &TeamView, _orders: &[(usize, Order)]) -> Vec<(usize, recreation_towers::Posture)> {
        vec![]
    }

    /// The standing orders that go with `orders`, given just now: `(drone, standing order)`.
    fn standing(&mut self, _view: &TeamView, _orders: &[(usize, Order)]) -> Vec<(usize, Standing)> {
        vec![]
    }

    /// The queues that go with `orders`, given just now: `(drone, queue)`. A drone with no entry
    /// gets none. By default each standing order is a queue of one.
    fn queue(&mut self, view: &TeamView, orders: &[(usize, Order)]) -> Vec<(usize, Vec<Queued>)> {
        self.standing(view, orders).into_iter().map(|(k, s)| (k, vec![Queued::from(s)])).collect()
    }

    /// The unit of drone `k` of `team`: its own brain on board. By default the [`Autopilot`]. It
    /// is made once, before the game, and shares nothing with the captain that a drone could not
    /// have on board.
    fn unit(&self, _team: Team, _k: usize) -> Box<dyn Unit> {
        Box::new(Autopilot)
    }

    /// Gives the captain an advisor (see [`Command::advised_by`]); whether it takes advice.
    fn advised_by(&mut self, _advisor: Box<dyn Advise>, _delay: f32) -> bool {
        false
    }

    /// The team's board, for a record of the game (see [`Command::board`]); none by default.
    fn board(&self) -> Option<&recreation_towers::Board> {
        None
    }
}

impl<C: Captain + ?Sized> Captain for &mut C {
    fn loadout(&mut self, rules: &Rules) -> recreation_towers::Loadout {
        (**self).loadout(rules)
    }

    fn posture(&mut self, view: &TeamView, orders: &[(usize, Order)]) -> Vec<(usize, recreation_towers::Posture)> {
        (**self).posture(view, orders)
    }

    fn decide(&mut self, view: &TeamView) -> Result<Vec<(usize, Order)>, String> {
        (**self).decide(view)
    }

    fn standing(&mut self, view: &TeamView, orders: &[(usize, Order)]) -> Vec<(usize, Standing)> {
        (**self).standing(view, orders)
    }

    fn queue(&mut self, view: &TeamView, orders: &[(usize, Order)]) -> Vec<(usize, Vec<Queued>)> {
        (**self).queue(view, orders)
    }

    fn unit(&self, team: Team, k: usize) -> Box<dyn Unit> {
        (**self).unit(team, k)
    }

    fn advised_by(&mut self, advisor: Box<dyn Advise>, delay: f32) -> bool {
        (**self).advised_by(advisor, delay)
    }

    fn board(&self) -> Option<&recreation_towers::Board> {
        (**self).board()
    }
}

impl Captain for recreation_towers::Planner {
    fn decide(&mut self, view: &TeamView) -> Result<Vec<(usize, Order)>, String> {
        Ok(recreation_towers::Planner::decide(self, view))
    }
}

impl Captain for recreation_towers::Commander {
    fn decide(&mut self, view: &TeamView) -> Result<Vec<(usize, Order)>, String> {
        Ok(recreation_towers::Commander::decide(self, view))
    }

    /// The queues of the proposals that it took.
    fn queue(&mut self, _view: &TeamView, orders: &[(usize, Order)]) -> Vec<(usize, Vec<Queued>)> {
        orders.iter().map(|&(k, _)| (k, self.advised_queue(k))).filter(|(_, q)| !q.is_empty()).collect()
    }

    fn advised_by(&mut self, advisor: Box<dyn Advise>, delay: f32) -> bool {
        self.add_advisor(advisor, delay);
        true
    }

    fn board(&self) -> Option<&recreation_towers::Board> {
        Some(recreation_towers::Commander::board(self))
    }
}

/// A captain as a [`Command`]: its orders go out with the queues it prepares for them.
pub struct Directing<C>(pub C);

impl<C: Captain> Command for Directing<C> {
    fn decide(&mut self, view: &TeamView) -> Result<Vec<Directive>, String> {
        let orders = self.0.decide(view)?;
        let queues = self.0.queue(view, &orders);
        let postures = self.0.posture(view, &orders);
        Ok(orders
            .into_iter()
            .map(|(k, order)| {
                let queue = queues.iter().find(|(j, _)| *j == k).map(|(_, q)| q.clone()).unwrap_or_default();
                let posture = postures.iter().find(|(j, _)| *j == k).map(|&(_, p)| p);
                Directive { drone: k, order, queue, posture }
            })
            .collect())
    }

    fn advised_by(&mut self, advisor: Box<dyn Advise>, delay: f32) -> bool {
        self.0.advised_by(advisor, delay)
    }

    fn board(&self) -> Option<&recreation_towers::Board> {
        self.0.board()
    }
}

/// Who plays: a [`Command`] for each team and a [`Unit`] for each drone, the drones of Blue first.
pub struct Roster<'a> {
    pub blue: Box<dyn Command + 'a>,
    pub red: Box<dyn Command + 'a>,
    pub units: Vec<Box<dyn Unit + 'a>>,
}

impl<'a> Roster<'a> {
    /// The two commanders, and `unit(team, k)` for drone `k` of each team.
    pub fn new(
        rules: &Rules,
        blue: impl Command + 'a,
        red: impl Command + 'a,
        mut unit: impl FnMut(Team, usize) -> Box<dyn Unit + 'a>,
    ) -> Roster<'a> {
        let units =
            Team::BOTH.into_iter().flat_map(|t| (0..rules.drones).map(move |k| (t, k))).map(|(t, k)| unit(t, k));
        Roster { blue: Box::new(blue), red: Box::new(red), units: units.collect() }
    }

    /// Two captains, each with the units it makes.
    pub fn of_captains(rules: &Rules, blue: impl Captain + 'a, red: impl Captain + 'a) -> Roster<'a> {
        let units = Team::BOTH.into_iter().flat_map(|t| (0..rules.drones).map(move |k| (t, k))).map(|(t, k)| {
            let captain = if t == Team::Blue { &blue as &dyn Captain } else { &red };
            captain.unit(t, k)
        });
        let units = units.collect();
        Roster { blue: Box::new(Directing(blue)), red: Box::new(Directing(red)), units }
    }

    /// Gives `team`'s commander an advisor, whose proposals reach it `delay` s of game time after the
    /// map it was shown (the arena has no threads: the delay is in game time, so a game is
    /// reproducible for its seed). Fails if the commander takes no advice.
    pub fn with_advisor(
        mut self,
        team: Team,
        advisor: impl Advise + 'static,
        delay: f32,
    ) -> Result<Roster<'a>, String> {
        let command = if team == Team::Blue { &mut self.blue } else { &mut self.red };
        if command.advised_by(Box::new(advisor), delay) {
            Ok(self)
        } else {
            Err(format!("the {team:?} commander takes no advice"))
        }
    }

    /// Replaces the unit of drone `k` of `team`.
    pub fn with_unit(mut self, rules: &Rules, team: Team, k: usize, unit: impl Unit + 'a) -> Roster<'a> {
        self.units[team.index() * rules.drones + k] = Box::new(unit);
        self
    }
}

/// A drone flying its order: where it is, its heading, and the order it flies.
#[derive(Clone, Copy, Debug)]
pub struct Flyer {
    pub team: Team,
    pub k: usize,
    pub at: Vec2,
    pub alt: f32,
    /// Radians from north, clockwise.
    pub heading: f32,
    pub speed: f32,
    /// Its airspeed now (m/s): its cruise, or a sprint when it intercepts.
    pub pace: f32,
    pub flying: bool,
    pub order: Option<Order>,
    /// Where it circles on Hold: where it was when it got the order.
    hold: Vec2,
}

impl Flyer {
    /// Where the enemy drone `k` (by its number in its team) will be in a moment, and how high: by
    /// its own camera if it sees it, else where its team last saw it. `None` if it is down or never seen.
    fn quarry(&self, game: &Game, k: usize) -> Option<(Vec2, f32)> {
        let (me, j) = (game.drone(self.team, self.k), game.drone(self.team.other(), k));
        let e = &game.drones[j];
        if e.phase == Phase::Down {
            return None;
        }
        if game.drone_senses(me).contains(&j) {
            return Some((e.at + e.vel * 0.5, e.alt));
        }
        game.maps[self.team.index()].drones[j].map(|s| (s.at, s.alt))
    }

    /// The point it circles for its order, and the radius.
    fn circle(&self, game: &Game) -> (Vec2, f32) {
        match self.order {
            Some(Order::Take(t)) => (game.towers[t].at, ORBIT_RADIUS),
            Some(Order::Goto(p)) => (p, ORBIT_RADIUS),
            Some(Order::Circle(p, r)) => (p, r),
            Some(Order::Home | Order::Land) => (game.rules.base(self.team), ORBIT_RADIUS),
            Some(Order::Hold) => (self.hold, ORBIT_RADIUS),
            // With no track of its quarry, a hunter circles where it is.
            Some(Order::Intercept(_)) => (self.hold, ORBIT_RADIUS),
            // As the server: a drone its seat has not ordered yet circles over its base.
            None => (game.rules.base(self.team), ORBIT_RADIUS),
        }
    }

    /// One step: climbs out, then flies round its circle (a vector field, as the executor's
    /// orbit), its turn limited by the bank, carried by the wind.
    pub fn step(&mut self, game: &Game, wind: Vec2, takeoff_at: f32, dt: f32) {
        let landing = self.order == Some(Order::Land);
        if !self.flying {
            // A drone told to land stays on the ground until it gets another order.
            if game.time < takeoff_at || landing {
                return;
            }
            self.alt += CLIMB_RATE * dt;
            if self.alt >= TAKEOFF_HEIGHT {
                self.flying = true;
                self.hold = self.at;
            }
            return;
        }
        self.pace = self.speed;
        if let Some(Order::Intercept(k)) = self.order
            && let Some((at, alt)) = self.quarry(game, k)
        {
            // Straight at where the quarry will be a moment from now, as fast as it can, and to its height.
            let to = at - self.at;
            let want = to.y.atan2(to.x);
            let err =
                (want - self.heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            self.pace = SPRINT;
            let max_rate = G * BANK.tan() / self.pace;
            self.heading += (2.0 * err).clamp(-max_rate, max_rate) * dt;
            self.at += (Vec2::new(self.heading.cos(), self.heading.sin()) * self.pace + wind) * dt;
            self.alt += (alt - self.alt).clamp(-2.0 * VERTICAL * dt, 2.0 * VERTICAL * dt);
            return;
        }
        let (centre, radius) = self.circle(game);
        let r = self.at - centre;
        let d = r.length();
        // On its base's circle, a drone told to land comes straight down (a VTOL in QLAND).
        if landing && d <= radius + 10.0 {
            self.alt = (self.alt - VERTICAL * dt).max(0.0);
            if self.alt == 0.0 {
                self.flying = false;
            }
            return;
        }
        let phi = if d > 1.0 { r.y.atan2(r.x) } else { self.heading - std::f32::consts::FRAC_PI_2 };
        // Clockwise round the circle, bending towards it from outside or inside.
        let want = phi + std::f32::consts::FRAC_PI_2 + (2.0 * (d - radius) / radius).atan();
        let err = (want - self.heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let max_rate = G * BANK.tan() / self.speed;
        self.heading += (1.5 * err).clamp(-max_rate, max_rate) * dt;
        let air = Vec2::new(self.heading.cos(), self.heading.sin()) * self.speed;
        self.at += (air + wind) * dt;
        // On its circle at a tower it takes, it comes down below the treetops: only a low drone
        // takes a tower.
        let taking = matches!(self.order, Some(Order::Take(_))) && d <= radius + 20.0;
        let target = if taking { low_height(self.team, self.k) } else { orbit_height(self.team, self.k) };
        self.alt += (target - self.alt).clamp(-VERTICAL * dt, VERTICAL * dt);
    }
}

/// How one game went.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TowersResult {
    pub seed: u64,
    pub outcome: Outcome,
    /// Blue's, Red's.
    pub score: [f32; 2],
    /// How long it lasted (s).
    pub length: f32,
    /// Drones that took off.
    pub flew: usize,
    /// Towers each team held at the end.
    pub held: [usize; 2],
    /// Drone-seconds out of contact in the radio shadows, for Blue and for Red.
    #[serde(default)]
    pub dark: [f32; 2],
    /// Drones that went down with an empty battery, for Blue and for Red.
    #[serde(default)]
    pub downs: [usize; 2],
}

impl TowersResult {
    /// The score of the game for `team`: +1 for a win, -1 for a loss, 0 for a draw, plus the points
    /// it scored more than the other, over the score that wins.
    pub fn score_for(&self, team: Team, win: f32) -> f32 {
        let result = match self.outcome {
            Outcome::Won(t) if t == team => 1.0,
            Outcome::Won(_) => -1.0,
            Outcome::Draw => 0.0,
        };
        result + (self.score[team.index()] - self.score[team.other().index()]) / win
    }
}

/// A game in progress: the referee, the drones flying their orders, and the orders on their way.
pub struct Match<'u> {
    pub game: Game,
    pub flyers: Vec<Flyer>,
    seed: u64,
    wind: Vec2,
    /// How long an order takes to reach its drone (s).
    delay: f32,
    /// Orders on their way: when the drone flies it, the drone's index in the game, and what it is told.
    pending: Vec<(f32, usize, Directive)>,
    /// What each drone was told: its order and its queue.
    told: Vec<Instruction>,
    next_decision: f32,
    dark: [f32; 2],
    /// Each drone is down now, and how many times each team's drones went down.
    down: Vec<bool>,
    downs: [usize; 2],
    /// Each drone has taken off.
    took_off: Vec<bool>,
    /// The unit of each drone: its own brain, run on every step.
    units: Vec<Box<dyn Unit + 'u>>,
    /// The record of the game, if it is being recorded (`plans/game-tooling.md`).
    pub recorder: Option<recreation_towers::record::Recorder>,
}

impl<'u> Match<'u> {
    /// The start of a game on `seed`: the drones on the ground, the wind and the delay drawn.
    pub fn new(seed: u64) -> Match<'u> {
        Match::with_rules(Rules::default(), seed)
    }

    /// The same, with the rules of the game. Every drone has the default unit.
    pub fn with_rules(rules: Rules, seed: u64) -> Match<'u> {
        let units = (0..2 * rules.drones).map(|_| Box::new(Autopilot) as Box<dyn Unit + 'u>).collect();
        Match::with_units(rules, seed, units)
    }

    /// The same, with a unit for each drone, the drones of Blue first.
    pub fn with_units(rules: Rules, seed: u64, units: Vec<Box<dyn Unit + 'u>>) -> Match<'u> {
        Match::of_game(Game::new(rules), seed, units)
    }

    /// The same, from a game at its start (with the teams' loadouts).
    fn of_game(mut game: Game, seed: u64, units: Vec<Box<dyn Unit + 'u>>) -> Match<'u> {
        let rules = game.rules;
        assert_eq!(units.len(), 2 * rules.drones, "a unit for each drone");
        let mut rng = fastrand::Rng::with_seed(seed);
        let wind = {
            let (speed, dir) = (rng.f32() * WIND_MAX, rng.f32() * std::f32::consts::TAU);
            Vec2::new(dir.cos(), dir.sin()) * speed
        };
        let delay = DELAY.0 + rng.f32() * (DELAY.1 - DELAY.0);
        let flyers = game
            .drones
            .iter()
            .enumerate()
            .map(|(i, d)| Flyer {
                team: d.team,
                k: i % rules.drones,
                at: d.at,
                alt: 0.0,
                heading: if d.team == Team::Blue { 0.0 } else { std::f32::consts::PI },
                speed: CRUISE * (0.95 + 0.1 * rng.f32()),
                pace: 0.0,
                flying: false,
                order: None,
                hold: d.at,
            })
            .map(|f| Flyer { pace: f.speed, ..f })
            .collect();
        // The weather (v4), drawn after everything today's game draws, so that today's games stay
        // as they were: wind up to twice today's, low cloud in half the games, poor visibility in half.
        let mut wind = wind;
        if rules.weather {
            let (speed, dir) = (rng.f32() * 2.0 * WIND_MAX, rng.f32() * std::f32::consts::TAU);
            wind = Vec2::new(dir.cos(), dir.sin()) * speed;
            game.weather.cloud_base = if rng.bool() { 40.0 + 50.0 * rng.f32() } else { 0.0 };
            game.weather.visibility = if rng.bool() { 100.0 + 150.0 * rng.f32() } else { 0.0 };
        }
        game.weather.wind = wind;
        // A weather front (events): a storm cell somewhere over the field, drifting with the wind,
        // for two to four minutes from 2 minutes in; its forecast off by up to half a minute.
        if rules.fronts {
            let from = 120.0 + rng.f32() * (rules.duration - 420.0);
            let until = from + 120.0 + rng.f32() * 120.0;
            let off = |rng: &mut fastrand::Rng| (rng.f32() * 2.0 - 1.0) * 30.0;
            let (r, a) = (400.0 * rng.f32().sqrt(), rng.f32() * std::f32::consts::TAU);
            let mut f = recreation_towers::Front::over(Vec2::new(a.cos(), a.sin()) * r, from, until);
            f.drift = wind;
            f.radius = 150.0 + 100.0 * rng.f32();
            f.cloud_base = 30.0 + 20.0 * rng.f32();
            f.visibility = 80.0 + 70.0 * rng.f32();
            f.told_from = from + off(&mut rng);
            f.told_until = until + off(&mut rng);
            game.fronts = vec![f];
        }
        // Faults (events): each drone, three times in ten, fails once, at a time and in a way drawn.
        if rules.faults {
            use recreation_towers::FaultKind::*;
            for i in 0..game.drones.len() {
                if rng.f32() < 0.3 {
                    let at = 60.0 + rng.f32() * (rules.duration - 120.0);
                    let kind = [Battery, Gps, Link][rng.usize(..3)];
                    game.fault_plan.push((at, i, kind));
                }
            }
        }
        // Taskings (events), drawn after everything else: two, at random towers, starting from 2
        // minutes in, each over by the end of the game.
        if rules.taskings {
            let latest = rules.duration - 120.0;
            // Only a tower both teams can fight for: not a home tower.
            let open: Vec<usize> =
                (0..game.towers.len()).filter(|&t| game.towers[t].kind != recreation_towers::Kind::Fort).collect();
            game.taskings = (0..2)
                .map(|_| {
                    let tower = open[rng.usize(..open.len())];
                    let mut k = recreation_towers::Tasking::at(tower, 120.0 + rng.f32() * (latest - 120.0));
                    if rules.tasking_factor > 0.0 {
                        k.factor = rules.tasking_factor;
                    }
                    k
                })
                .collect();
        }
        game.look();
        Match {
            game,
            flyers,
            seed,
            wind,
            delay,
            pending: vec![],
            told: vec![Instruction::default(); 2 * rules.drones],
            next_decision: 0.0,
            dark: [0.0; 2],
            down: vec![false; 2 * rules.drones],
            downs: [0; 2],
            took_off: vec![false; 2 * rules.drones],
            units,
            recorder: None,
        }
    }

    /// The start of a game between two captains (Blue's, Red's), each with its loadout and its
    /// units. A loadout the rules do not allow is refused.
    pub fn of_loadouts(rules: Rules, seed: u64, captains: [&mut dyn Captain; 2]) -> Result<Match<'u>, String> {
        let [blue, red] = captains;
        let game = Game::with_loadouts(rules, [&blue.loadout(&rules), &red.loadout(&rules)])?;
        let units = Team::BOTH
            .into_iter()
            .flat_map(|t| (0..rules.drones).map(move |k| (t, k)))
            .map(|(t, k)| if t == Team::Blue { blue.unit(t, k) } else { red.unit(t, k) })
            .collect();
        Ok(Match::of_game(game, seed, units))
    }

    /// One step with captains: see [`Match::step_with`]. Each team's commander is its captain's
    /// [`Directing`]; the drones' units are the ones the match was built with.
    pub fn step(&mut self, blue: &mut dyn Captain, red: &mut dyn Captain) -> Result<(), String> {
        self.step_with(&mut Directing(blue), &mut Directing(red))
    }

    /// One step: the commanders decide when it is time, the orders arrive, each unit flies its
    /// drone, the referee steps.
    pub fn step_with(&mut self, blue: &mut dyn Command, red: &mut dyn Command) -> Result<(), String> {
        let (game, flyers) = (&mut self.game, &mut self.flyers);
        let drones = game.rules.drones;
        if game.time >= self.next_decision {
            self.next_decision += DECIDE_EVERY;
            for team in Team::BOTH {
                let commander: &mut dyn Command = if team == Team::Blue { &mut *blue } else { &mut *red };
                let directives = commander.decide(&game.view(team))?;
                if let Some(rec) = &mut self.recorder {
                    let orders: Vec<(usize, Order)> = directives.iter().map(|d| (d.drone, d.order)).collect();
                    rec.orders(game.time, team, &orders);
                }
                for d in directives.into_iter().filter(|d| d.drone < drones) {
                    self.pending.push((game.time + self.delay, game.drone(team, d.drone), d));
                }
            }
        }
        // An order reaches a drone that is in contact when it arrives; one in a radio shadow
        // never hears it.
        self.pending.retain(|(when, i, d)| {
            if game.time < *when {
                return true;
            }
            if !game.jammed[*i] {
                self.told[*i].give_queue(d.order, d.queue.clone());
                if let Some(p) = d.posture {
                    game.posture[*i] = p;
                }
            }
            false
        });
        for (i, told) in self.told.iter_mut().enumerate() {
            // Each drone's unit runs on every step, in contact or not, from what the drone has on
            // board and what it was told. What it returns is the order the drone flies.
            let flown = self.units[i].fly(&OnBoard::new(game, i), told);
            if flyers[i].order != flown {
                flyers[i].hold = flyers[i].at;
                flyers[i].order = flown;
            }
        }
        for (i, f) in flyers.iter_mut().enumerate() {
            // The referee puts a drone down when its battery is empty, and stands it at its base
            // again later: a drone that is down does not fly, and one that is back starts again.
            if game.drones[i].phase == Phase::Down {
                if !self.down[i] {
                    self.down[i] = true;
                    f.flying = false;
                    self.downs[game.drones[i].team.index()] += 1;
                    self.pending.retain(|p| p.1 != i);
                }
                continue;
            }
            if self.down[i] {
                self.down[i] = false;
                let d = game.drones[i];
                let heading = if d.team == Team::Blue { 0.0 } else { std::f32::consts::PI };
                *f = Flyer { at: d.at, alt: 0.0, heading, flying: false, order: None, hold: d.at, ..*f };
                self.told[i] = Instruction::default();
                self.units[i].restart();
            }
            f.step(game, self.wind, TAKEOFF_APART * (i % drones) as f32, DT);
            self.took_off[i] |= f.flying;
            let d = &mut game.drones[i];
            d.at = f.at;
            d.alt = f.alt;
            d.vel = Vec2::new(f.heading.cos(), f.heading.sin()) * f.pace + self.wind;
            d.phase = if f.flying { Phase::Flying } else { Phase::Ground };
        }
        game.step(DT);
        for (_, d) in game.drones.iter().enumerate().filter(|(i, _)| game.jammed[*i]) {
            self.dark[d.team.index()] += DT;
        }
        if let Some(rec) = &mut self.recorder {
            let flown: Vec<Option<Order>> = flyers.iter().map(|f| f.order).collect();
            rec.step(game, &flown, [blue.board(), red.board()]);
        }
        Ok(())
    }

    /// How it went, once it is over.
    pub fn result(&self) -> Option<TowersResult> {
        let outcome = self.game.outcome?;
        let held = |team| self.game.towers.iter().filter(|t| t.holder == Some(team)).count();
        Some(TowersResult {
            seed: self.seed,
            outcome,
            score: self.game.score,
            length: self.game.time,
            flew: self.took_off.iter().filter(|&&t| t).count(),
            held: [held(Team::Blue), held(Team::Red)],
            dark: self.dark,
            downs: self.downs,
        })
    }
}

/// The rules the league plays by: the defaults, on the layout that `SIM001_LAYOUT` names
/// (`chain`; anything else is the valley). A captain's own process reads the same variable.
pub fn league_rules() -> Rules {
    let layout = match std::env::var("SIM001_LAYOUT").as_deref() {
        Ok("chain") => recreation_towers::map::LayoutKind::Chain,
        _ => recreation_towers::map::LayoutKind::Valley,
    };
    Rules { layout, ..Rules::default() }
}

/// Plays one game: `blue` against `red`, on `seed`.
pub fn play(blue: &mut dyn Captain, red: &mut dyn Captain, seed: u64) -> Result<TowersResult, String> {
    play_with(league_rules(), blue, red, seed)
}

/// The same, with the rules of the game.
pub fn play_with(
    rules: Rules,
    blue: &mut dyn Captain,
    red: &mut dyn Captain,
    seed: u64,
) -> Result<TowersResult, String> {
    let mut m = Match::of_loadouts(rules, seed, [&mut *blue, &mut *red])?;
    loop {
        if let Some(result) = m.result() {
            return Ok(result);
        }
        m.step(blue, red)?;
    }
}

/// Plays one game between two captains, as [`play_with`] does, and writes its record to `out`
/// (`plans/game-tooling.md`); `sides` says who plays each side, for the record's header.
pub fn play_recorded(
    rules: Rules,
    blue: &mut dyn Captain,
    red: &mut dyn Captain,
    seed: u64,
    sides: [String; 2],
    out: Box<dyn std::io::Write + Send>,
) -> Result<TowersResult, String> {
    let mut m = Match::of_loadouts(rules, seed, [&mut *blue, &mut *red])?;
    let header = recreation_towers::record::Header::of(&m.game, seed, sides);
    m.recorder = Some(recreation_towers::record::Recorder::new(out, &m.game, header));
    loop {
        if let Some(result) = m.result() {
            if let Some(e) = m.recorder.as_ref().and_then(|r| r.error.clone()) {
                return Err(format!("the record: {e}"));
            }
            return Ok(result);
        }
        m.step(blue, red)?;
    }
}

/// Plays one game by the rules, with a roster: a commander for each team and a unit for each drone.
pub fn play_roster(rules: Rules, roster: Roster<'_>, seed: u64) -> Result<TowersResult, String> {
    let Roster { mut blue, mut red, units } = roster;
    let mut m = Match::with_units(rules, seed, units);
    loop {
        if let Some(result) = m.result() {
            return Ok(result);
        }
        m.step_with(&mut blue, &mut red)?;
    }
}

/// A captain in a process of its own: the seat's JSON lines on its stdin and stdout. It gets
/// `{"Start": {"team": ..., "tuning": [...]}}` before each game and a `TeamView` for each
/// decision, and answers each with a line: `"ok"`, or a list of `[drone, order]` or
/// `[drone, order, queue]` (the queue that goes with the order, as a list of [`Queued`]). Only
/// `decide` crosses: the drones' units are the default.
pub struct SeatProcess {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
    /// The queues of the last reply.
    queues: Vec<(usize, Vec<Queued>)>,
}

/// One order of a captain's reply: the old reply is `[drone, order]`, a reply with a queue
/// `[drone, order, queue]`. Both are read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Reply {
    Plain(usize, Order),
    Queued(usize, Order, Vec<Queued>),
}

impl From<&Directive> for Reply {
    /// An order with no queue is sent as it always was.
    fn from(d: &Directive) -> Reply {
        if d.queue.is_empty() {
            Reply::Plain(d.drone, d.order)
        } else {
            Reply::Queued(d.drone, d.order, d.queue.clone())
        }
    }
}

impl From<Reply> for Directive {
    fn from(r: Reply) -> Directive {
        match r {
            Reply::Plain(drone, order) => Directive::new(drone, order),
            Reply::Queued(drone, order, queue) => Directive::with_queue(drone, order, queue),
        }
    }
}

/// A line to a captain's process.
#[derive(Serialize, Deserialize)]
pub enum ToCaptain {
    Start { team: Team, tuning: Vec<f32> },
    View(Box<TeamView>),
}

impl SeatProcess {
    /// Starts `command` (with `args`, in `dir`), a program that runs [`serve`].
    pub fn spawn(command: &str, args: &[&str], dir: &std::path::Path) -> Result<SeatProcess, String> {
        let mut child = std::process::Command::new(command)
            .args(args)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("{command}: {e}"))?;
        let to = child.stdin.take().unwrap();
        let from = BufReader::new(child.stdout.take().unwrap());
        Ok(SeatProcess { child, to, from, queues: vec![] })
    }

    fn ask(&mut self, msg: &ToCaptain) -> Result<String, String> {
        writeln!(self.to, "{}", serde_json::to_string(msg).unwrap()).map_err(|e| e.to_string())?;
        let mut line = String::new();
        self.from.read_line(&mut line).map_err(|e| e.to_string())?;
        if line.is_empty() {
            return Err("the captain's process ended".into());
        }
        Ok(line)
    }

    /// A new game, as `team`, with `tuning`.
    pub fn start(&mut self, team: Team, tuning: &CommanderTuning) -> Result<(), String> {
        self.ask(&ToCaptain::Start { team, tuning: tuning.to_array().to_vec() }).map(|_| ())
    }
}

impl Captain for SeatProcess {
    fn decide(&mut self, view: &TeamView) -> Result<Vec<(usize, Order)>, String> {
        let line = self.ask(&ToCaptain::View(Box::new(view.clone())))?;
        let reply: Vec<Reply> = serde_json::from_str(&line).map_err(|e| format!("the captain said {line:?}: {e}"))?;
        let directives: Vec<Directive> = reply.into_iter().map(Directive::from).collect();
        self.queues = directives.iter().filter(|d| !d.queue.is_empty()).map(|d| (d.drone, d.queue.clone())).collect();
        Ok(directives.into_iter().map(|d| (d.drone, d.order)).collect())
    }

    fn queue(&mut self, _: &TeamView, _: &[(usize, Order)]) -> Vec<(usize, Vec<Queued>)> {
        std::mem::take(&mut self.queues)
    }
}

impl Drop for SeatProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Serves a captain on `input` and `output` (a [`SeatProcess`]'s other end): this build's
/// `Commander`, with the tuning each game starts with.
pub fn serve(input: impl BufRead, output: impl Write) -> Result<(), String> {
    serve_with(input, output, |tuning| Box::new(Commander::with_tuning(league_rules(), tuning)))
}

/// The same with any [`Command`], made from the tuning each game starts with. Each reply carries
/// the queue of each order that has one.
pub fn serve_with(
    input: impl BufRead,
    mut output: impl Write,
    make: impl Fn(CommanderTuning) -> Box<dyn Command>,
) -> Result<(), String> {
    let mut captain: Option<Box<dyn Command>> = None;
    for line in input.lines() {
        let line = line.map_err(|e| e.to_string())?;
        let reply = match serde_json::from_str::<ToCaptain>(&line).map_err(|e| e.to_string())? {
            ToCaptain::Start { tuning, .. } => {
                let tuning = <[f32; CommanderTuning::LEN]>::try_from(tuning)
                    .ok()
                    .and_then(|a| CommanderTuning::from_array(&a))
                    .ok_or("a tuning out of bounds")?;
                captain = Some(make(tuning));
                "\"ok\"".to_string()
            }
            ToCaptain::View(view) => {
                let c = captain.as_mut().ok_or("a view before the start")?;
                let reply: Vec<Reply> = c.decide(&view)?.iter().map(Reply::from).collect();
                serde_json::to_string(&reply).unwrap()
            }
        };
        writeln!(output, "{reply}").map_err(|e| e.to_string())?;
        output.flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A writer that keeps what it is given.
    #[derive(Clone, Default)]
    struct Kept(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Kept {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_recorded_game_plays_as_an_unrecorded_one_and_its_record_ends_as_it_did() {
        use recreation_towers::record::{self, Line};
        let rules = Rules::default();
        let advised = || recreation_towers::Commander::new(rules);
        let plain = play_with(rules, &mut advised(), &mut advised(), 5).unwrap();
        let kept = Kept::default();
        let sides = ["commander".to_string(), "commander".to_string()];
        let recorded = play_recorded(rules, &mut advised(), &mut advised(), 5, sides, Box::new(kept.clone())).unwrap();
        assert_eq!(plain, recorded);
        let lines = record::read(&String::from_utf8(kept.0.lock().unwrap().clone()).unwrap()).unwrap();
        assert!(matches!(&lines[0], Line::Header(h) if h.seed == 5));
        let Some(Line::End(end)) = lines.last() else { panic!("{:?}", lines.last()) };
        assert_eq!(end.outcome, recorded.outcome);
        let ticks = lines.iter().filter(|l| matches!(l, Line::Tick(_))).count();
        assert!(ticks as f32 >= recorded.length / record::TICK_EVERY - 2.0, "{ticks} ticks in {} s", recorded.length);
        assert!(lines.iter().any(|l| matches!(l, Line::Orders { .. })));
        assert!(lines.iter().any(|l| matches!(l, Line::Spotted { .. })));
        assert!(lines.iter().any(|l| matches!(l, Line::Taken { .. })));
        // The default commander has the lookahead: its proposals are on the board in the record.
        assert!(lines.iter().any(|l| matches!(l, Line::Board { .. })));
    }

    fn default() -> Commander {
        Commander::new(Rules::default())
    }

    #[test]
    fn a_drone_flies_to_its_tower_and_circles_it_low_in_the_circle() {
        let game = Game::new(Rules::default());
        let mut f = Flyer {
            team: Team::Blue,
            k: 0,
            at: game.rules.base(Team::Blue),
            alt: 0.0,
            heading: 0.0,
            speed: CRUISE,
            pace: CRUISE,
            flying: false,
            order: Some(Order::Take(game.tower("west"))),
            hold: Vec2::ZERO,
        };
        let west = game.towers[game.tower("west")].at;
        let mut inside = 0;
        for i in 0..1200 {
            f.step(&game, Vec2::new(3.0, 0.0), 0.0, DT);
            if i >= 600 && f.at.distance(west) <= game.rules.circle_radius && f.flying {
                inside += 1;
            }
        }
        assert!(inside > 550, "in the west tower's circle for {inside} of the last 600 steps");
        // Low, below the treetops: only a low drone takes a tower.
        assert!((f.alt - low_height(Team::Blue, 0)).abs() < 1.0 && f.alt < game.rules.treetop, "{}", f.alt);
    }

    #[test]
    fn a_game_between_two_captains_ends_with_every_drone_flown() {
        let r = play(&mut default(), &mut default(), 1).unwrap();
        assert_eq!(r.flew, 2 * Rules::default().drones);
        assert!(r.length <= Rules::default().duration + DT && r.length > 60.0, "{r:?}");
        assert!(r.score.iter().any(|s| *s > 0.0), "{r:?}");
    }

    #[test]
    fn the_same_seed_plays_the_same_game() {
        let a = play(&mut default(), &mut default(), 7).unwrap();
        let b = play(&mut default(), &mut default(), 7).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn a_captain_in_a_process_plays_as_it_would_here() {
        // The other end of the pipe is `serve`, on a thread.
        let (to_r, to_w) = std::io::pipe().unwrap();
        let (from_r, from_w) = std::io::pipe().unwrap();
        std::thread::spawn(move || serve(BufReader::new(to_r), from_w));
        struct Piped(std::io::PipeWriter, BufReader<std::io::PipeReader>);
        impl Captain for Piped {
            fn decide(&mut self, view: &TeamView) -> Result<Vec<(usize, Order)>, String> {
                let msg = serde_json::to_string(&ToCaptain::View(Box::new(view.clone()))).unwrap();
                writeln!(self.0, "{msg}").unwrap();
                let mut line = String::new();
                self.1.read_line(&mut line).unwrap();
                serde_json::from_str(&line).map_err(|e| e.to_string())
            }
        }
        let mut piped = Piped(to_w, BufReader::new(from_r));
        let start = ToCaptain::Start { team: Team::Red, tuning: CommanderTuning::DEFAULT.to_array().to_vec() };
        writeln!(piped.0, "{}", serde_json::to_string(&start).unwrap()).unwrap();
        let mut ok = String::new();
        piped.1.read_line(&mut ok).unwrap();
        assert_eq!(ok.trim(), "\"ok\"");
        let here = play(&mut default(), &mut default(), 3).unwrap();
        let there = play(&mut default(), &mut piped, 3).unwrap();
        assert_eq!(here, there);
    }

    #[test]
    fn a_drone_with_no_order_circles_over_its_base_as_the_server_flies_it() {
        struct Silent;
        impl Captain for Silent {
            fn decide(&mut self, _: &TeamView) -> Result<Vec<(usize, Order)>, String> {
                Ok(vec![])
            }
        }
        let r = play(&mut Silent, &mut Silent, 5).unwrap();
        // Neither team leaves its base: nothing is taken, and each scores from its home tower.
        assert_eq!(r.held, [1, 1], "{r:?}");
        assert_eq!(r.outcome, Outcome::Draw);
    }

    #[test]
    fn the_score_is_the_result_and_the_margin() {
        let r = TowersResult {
            seed: 0,
            outcome: Outcome::Won(Team::Blue),
            score: [500.0, 250.0],
            length: 300.0,
            flew: 6,
            held: [3, 1],
            dark: [0.0; 2],
            downs: [0; 2],
        };
        assert_eq!(r.score_for(Team::Blue, 500.0), 1.5);
        assert_eq!(r.score_for(Team::Red, 500.0), -1.5);
    }

    /// A captain that gives Blue's first drone the same order at every decision, in contact or
    /// not, with a standing order.
    struct First(Order, Option<Standing>);

    impl Captain for First {
        fn decide(&mut self, view: &TeamView) -> Result<Vec<(usize, Order)>, String> {
            Ok(if view.team == Team::Blue { vec![(0, self.0)] } else { vec![] })
        }

        fn standing(&mut self, _: &TeamView, orders: &[(usize, Order)]) -> Vec<(usize, Standing)> {
            orders.iter().filter_map(|&(k, _)| self.1.map(|s| (k, s))).collect()
        }
    }

    struct Silent;

    impl Captain for Silent {
        fn decide(&mut self, _: &TeamView) -> Result<Vec<(usize, Order)>, String> {
            Ok(vec![])
        }
    }

    /// Where Blue's first drone circles: deep in the shadow of the Red home tower (a circle of 40 m
    /// stays inside it), or outside it.
    fn put_blue(m: &mut Match, shadow: bool) -> usize {
        let i = m.game.drone(Team::Blue, 0);
        let red = m.game.tower("Red home");
        m.game.towers[red].holder = Some(Team::Red);
        let at = m.game.towers[red].at + if shadow { Vec2::new(-30.0, 0.0) } else { Vec2::new(-300.0, 0.0) };
        let f = &mut m.flyers[i];
        (f.at, f.alt, f.flying, f.hold) = (at, 50.0, true, at);
        m.game.drones[i].at = at;
        m.game.drones[i].alt = 50.0;
        m.game.drones[i].phase = Phase::Flying;
        m.game.look();
        i
    }

    fn run(m: &mut Match, secs: f32, blue: &mut dyn Captain) {
        for _ in 0..(secs / DT).round() as usize {
            m.step(blue, &mut Silent).unwrap();
        }
    }

    #[test]
    fn a_drone_in_a_radio_shadow_hears_no_order() {
        let mut m = Match::new(1);
        let i = put_blue(&mut m, true);
        let west = m.game.tower("west");
        run(&mut m, 3.0, &mut First(Order::Take(west), None));
        assert!(m.game.jammed[i], "the drone is in the shadow");
        assert_eq!(m.flyers[i].order, None, "an order to a drone out of contact is lost");
    }

    #[test]
    fn a_drone_that_loses_its_link_flies_home() {
        // It holds where it is, in the shadow: the drone that flies out of the shadow is in contact.
        let mut m = Match::new(1);
        let i = put_blue(&mut m, true);
        m.told[i].give(Order::Hold, None);
        run(&mut m, 44.0, &mut Silent);
        assert!(m.game.jammed[i], "it holds in the shadow");
        assert_eq!(m.flyers[i].order, Some(Order::Hold));
        run(&mut m, 2.0, &mut Silent);
        assert_eq!(m.flyers[i].order, Some(Order::Home));
    }

    #[test]
    fn a_standing_order_given_in_contact_is_flown_in_the_shadow() {
        let mut m = Match::new(1);
        let i = put_blue(&mut m, false);
        let standing = Standing { after: 5.0, then: Order::Home };
        let mut captain = First(Order::Hold, Some(standing));
        run(&mut m, 3.0, &mut captain);
        assert_eq!(m.flyers[i].order, Some(Order::Hold));
        assert_eq!(m.told[i].standing(), Some(standing));
        // Into the shadow: out of contact. Not the failsafe's 20 s, but the standing order's 5 s.
        put_blue(&mut m, true);
        run(&mut m, 10.0, &mut Silent);
        assert_eq!(m.flyers[i].order, Some(Order::Home));
    }

    #[test]
    fn a_queue_given_in_contact_is_flown_down_in_the_shadow() {
        let mut m = Match::new(1);
        let i = put_blue(&mut m, true);
        let here = m.game.drones[i].at;
        let queue = vec![Queued::silent(1.0, Order::Goto(here)), Queued::done(Order::Home)];
        m.told[i].give_queue(Order::Hold, queue);
        run(&mut m, 0.5, &mut Silent);
        assert_eq!(m.flyers[i].order, Some(Order::Hold), "the first instruction waits for the silence");
        run(&mut m, 3.0, &mut Silent);
        assert_eq!(m.flyers[i].order, Some(Order::Home), "it is there, so the second instruction starts");
    }

    #[test]
    fn a_policy_with_a_queue_of_three_gives_the_next_tower_and_home() {
        let m = Match::new(1);
        let view = m.game.view(Team::Blue);
        let west = m.game.tower("west");
        let q = Chain.queue(&view, 0, Order::Take(west));
        assert_eq!(q.len(), 3);
        assert_eq!(q[0], Queued::silent(0.0, Order::Take(west)));
        assert!(matches!(q[1], Queued { when: recreation_towers::When::Done, order: Order::Take(t) } if t != west));
        assert_eq!(q[2], Queued::done(Order::Home));
    }

    fn tired() -> Rules {
        Rules { light_battery: 150.0, standard_battery: 240.0, heavy_battery: 300.0, ..Rules::default() }
    }

    #[test]
    fn a_drone_with_an_empty_battery_is_down_and_flies_again_after_the_respawn() {
        let mut m = Match::with_rules(tired(), 1);
        let i = put_blue(&mut m, false);
        m.game.battery[i] = 5.0;
        m.told[i].give(Order::Hold, None);
        run(&mut m, 6.0, &mut Silent);
        assert_eq!(m.game.drones[i].phase, Phase::Down);
        assert!(!m.flyers[i].flying, "a drone that is down does not fly");
        let down_at = m.game.drones[i].at;
        run(&mut m, 90.0, &mut Silent);
        assert_eq!(m.game.drones[i].phase, Phase::Down);
        assert_eq!(m.game.drones[i].at, down_at, "it stays where it fell");
        run(&mut m, 12.0, &mut Silent);
        assert!(m.game.drones[i].at.distance(m.game.rules.base(Team::Blue)) < 60.0, "back at its base");
        assert_eq!(m.game.battery[i], 240.0);
        run(&mut m, 10.0, &mut Silent);
        assert!(m.flyers[i].flying, "it takes off again");
        assert_eq!(m.flyers[i].order, None, "and has to be told what to do");
    }

    #[test]
    fn a_drone_told_to_land_lands_at_its_base_and_stays_until_a_new_order() {
        let mut m = Match::new(1);
        let i = put_blue(&mut m, false);
        m.told[i].give(Order::Land, None);
        run(&mut m, 60.0, &mut Silent);
        let base = m.game.rules.base(Team::Blue);
        assert_eq!(m.game.drones[i].phase, Phase::Ground, "{:?}", m.flyers[i]);
        assert!(m.game.drones[i].at.distance(base) < m.game.rules.pad_radius, "on its base's pad");
        run(&mut m, 30.0, &mut Silent);
        assert_eq!(m.game.drones[i].phase, Phase::Ground, "it stays down");
        let west = m.game.tower("west");
        m.told[i].give(Order::Take(west), None);
        run(&mut m, 10.0, &mut Silent);
        assert!(m.flyers[i].flying, "a new order takes it up again");
    }

    #[test]
    fn with_the_v4_rules_a_drone_that_lands_gets_a_full_battery() {
        // Over its base: circling there for 50 s would add 3 s a second, from 30 s to 180 s.
        let over = |order| {
            let mut m = Match::with_rules(Rules::v4(), 1);
            let i = put_blue(&mut m, false);
            let at = m.game.rules.base(Team::Blue) + Vec2::new(0.0, 40.0);
            (m.flyers[i].at, m.flyers[i].hold, m.game.drones[i].at) = (at, at, at);
            m.game.battery[i] = 30.0;
            m.told[i].give(order, None);
            run(&mut m, 50.0, &mut Silent);
            m.game.battery[i]
        };
        assert!(over(Order::Home) < 200.0, "circling: {}", over(Order::Home));
        assert_eq!(over(Order::Land), 240.0);
    }

    /// A captain that brings a loadout of its own and sends nobody anywhere.
    struct Brings(recreation_towers::Loadout);

    impl Captain for Brings {
        fn decide(&mut self, _: &TeamView) -> Result<Vec<(usize, Order)>, String> {
            Ok(vec![])
        }

        fn loadout(&mut self, _: &Rules) -> recreation_towers::Loadout {
            self.0.clone()
        }
    }

    #[test]
    fn each_captain_brings_its_loadout_and_one_over_the_budget_is_refused() {
        use recreation_towers::{Airframe, Class, Loadout, Payload};
        let rules = Rules { duration: 5.0, ..Rules::v4() };
        let mut squad = Loadout::squad(&rules);
        squad.airframes[4] = Airframe::new(Class::Light, Payload::Tagger);
        let mut m = Match::of_loadouts(rules, 1, [&mut Brings(squad.clone()), &mut Silent]).unwrap();
        assert_eq!(m.game.drones[4].payload, Payload::Tagger);
        assert!(m.step(&mut Silent, &mut Silent).is_ok());
        let over = Loadout { airframes: vec![Airframe::plain(Class::Heavy); 6] };
        assert!(play_with(rules, &mut Brings(over), &mut Silent, 1).is_err());
        assert!(play_with(rules, &mut Brings(squad), &mut Silent, 1).is_ok());
    }

    #[test]
    fn a_spare_takes_off_in_place_of_a_lost_drone() {
        use recreation_towers::{Airframe, Class};
        let mut m = Match::with_rules(Rules::v4(), 1);
        let i = put_blue(&mut m, false);
        m.game.spares[0] = vec![Airframe::plain(Class::Light)];
        m.game.battery[i] = 2.0;
        m.told[i].give(Order::Hold, None);
        run(&mut m, 3.0, &mut Silent);
        assert_eq!(m.game.drones[i].phase, Phase::Down);
        run(&mut m, 31.0, &mut Silent);
        assert_eq!(m.game.drones[i].class, Class::Light);
        assert!(m.game.drones[i].at.distance(m.game.rules.base(Team::Blue)) < 60.0, "at its base");
        run(&mut m, 10.0, &mut Silent);
        assert!(m.flyers[i].flying, "the spare takes off");
    }

    /// A captain that orders every drone to hold, quiet.
    struct HushedHold;

    impl Captain for HushedHold {
        fn decide(&mut self, view: &TeamView) -> Result<Vec<(usize, Order)>, String> {
            Ok(view.drones.iter().map(|d| (d.k, Order::Hold)).collect())
        }

        fn posture(&mut self, _: &TeamView, orders: &[(usize, Order)]) -> Vec<(usize, recreation_towers::Posture)> {
            orders.iter().map(|&(k, _)| (k, recreation_towers::Posture::Quiet)).collect()
        }
    }

    #[test]
    fn a_drone_goes_quiet_when_its_order_says_so_and_one_in_a_shadow_does_not_hear_it() {
        use recreation_towers::Posture;
        let mut m = Match::with_rules(Rules::v4(), 1);
        let (i, j) = (put_blue(&mut m, false), m.game.drone(Team::Blue, 1));
        run(&mut m, 4.0, &mut HushedHold);
        assert_eq!((m.game.posture[i], m.game.posture[j]), (Posture::Quiet, Posture::Quiet));
        let mut m = Match::with_rules(Rules::v4(), 1);
        let i = put_blue(&mut m, true);
        run(&mut m, 4.0, &mut HushedHold);
        assert_eq!(m.game.posture[i], Posture::Loud, "in the shadow it hears nothing");
    }

    #[test]
    fn a_hunter_sent_to_intercept_an_enemy_drone_sprints_after_it_and_tags_it() {
        use recreation_towers::{Airframe, Class, Loadout, Payload};
        let rules = Rules::v4();
        let mut blue = Loadout::squad(&rules);
        blue.airframes[0] = Airframe::new(Class::Standard, Payload::Tagger);
        let mut m = Match::of_loadouts(rules, 1, [&mut Brings(blue), &mut Silent]).unwrap();
        let (hunter, red) = (m.game.drone(Team::Blue, 0), m.game.drone(Team::Red, 0));
        let west = m.game.tower("west");
        m.told[red].give(Order::Take(west), None);
        run(&mut m, 40.0, &mut Silent);
        // The hunter high, 60 m from the tower: its own camera has the quarry.
        let at = m.game.towers[west].at + Vec2::new(0.0, 60.0);
        let f = &mut m.flyers[hunter];
        (f.at, f.alt, f.flying, f.hold) = (at, 50.0, true, at);
        m.told[hunter].give(Order::Intercept(0), None);
        let mut sprinted = false;
        for _ in 0..1200 {
            m.step(&mut Silent, &mut Silent).unwrap();
            sprinted |= m.game.drones[hunter].vel.length() > rules.chase_speed;
            if m.game.drones[red].phase == Phase::Down {
                break;
            }
        }
        assert!(sprinted, "it chases faster than it cruises");
        assert_eq!(m.game.drones[red].phase, Phase::Down, "tagged within 2 minutes");
    }

    #[test]
    fn with_the_weather_on_each_seed_draws_its_weather_and_today_has_none() {
        let draws: Vec<_> =
            (0..40).map(|s| Match::with_rules(Rules { weather: true, ..Rules::v4() }, s).game.weather).collect();
        assert!(draws.iter().any(|w| w.cloud_base > 0.0) && draws.iter().any(|w| w.cloud_base == 0.0));
        assert!(draws.iter().any(|w| w.visibility > 0.0) && draws.iter().any(|w| w.visibility == 0.0));
        assert!(draws.iter().all(|w| w.wind.length() <= 10.0) && draws.iter().any(|w| w.wind.length() > 5.0));
        let m = Match::with_rules(Rules { weather: true, ..Rules::v4() }, 3);
        assert_eq!(m.game.weather.wind, m.wind, "the drones fly in the wind of the forecast");
        assert_eq!(m.game.view(Team::Blue).weather, m.game.weather, "and both teams are told it");
        let today = Match::new(3);
        assert_eq!((today.game.weather.cloud_base, today.game.weather.visibility), (0.0, 0.0));
    }

    #[test]
    fn with_taskings_each_seed_draws_two_and_today_has_none() {
        let rules = Rules::v4();
        for seed in 0..20 {
            let m = Match::with_rules(rules, seed);
            assert_eq!(m.game.taskings.len(), 2, "seed {seed}");
            for t in &m.game.taskings {
                assert!(t.tower < m.game.towers.len() && t.from >= 120.0 && t.until <= rules.duration, "{t:?}");
            }
        }
        let a = Match::with_rules(rules, 4).game.taskings;
        assert_ne!(a, Match::with_rules(rules, 5).game.taskings, "seeds differ");
        assert!(Match::new(4).game.taskings.is_empty());
    }

    #[test]
    fn with_fronts_each_seed_draws_one_that_drifts_with_the_wind_and_today_has_none() {
        for seed in 0..20 {
            let m = Match::with_rules(Rules::v4(), seed);
            let [f] = m.game.fronts.as_slice() else { panic!("one front: {:?}", m.game.fronts) };
            assert_eq!(f.drift, m.game.weather.wind);
            assert!(f.from >= 120.0 && f.until > f.from && f.until <= Rules::v4().duration, "{f:?}");
            assert!((f.told_from - f.from).abs() <= 30.0 && (f.told_until - f.until).abs() <= 30.0);
        }
        assert!(Match::new(4).game.fronts.is_empty());
    }

    #[test]
    fn with_faults_some_drones_of_each_seed_have_one_planned_and_today_none() {
        let plans: Vec<_> = (0..20).map(|s| Match::with_rules(Rules::v4(), s).game.fault_plan).collect();
        let n: usize = plans.iter().map(|p| p.len()).sum();
        assert!((20..=100).contains(&n), "about 3 of 10 drones a game: {n} in 20 games");
        for p in &plans {
            for &(at, i, _) in p {
                assert!(at >= 60.0 && at <= Rules::v4().duration - 60.0 && i < 10);
            }
        }
        assert!(Match::new(4).game.fault_plan.is_empty());
    }

    #[test]
    fn the_result_counts_the_drones_that_went_down() {
        let mut m = Match::with_rules(tired(), 1);
        let i = put_blue(&mut m, false);
        m.game.battery[i] = 2.0;
        m.told[i].give(Order::Hold, None);
        m.game.time = m.game.rules.duration - 10.0;
        run(&mut m, 11.0, &mut Silent);
        assert_eq!(m.result().unwrap().downs, [1, 0]);
    }

    // ---- The roster: a commander for each team, a unit for each drone ----

    use std::cell::RefCell;
    use std::rc::Rc;

    /// What a counting unit saw, for each drone: steps it ran, steps it ran flying in contact, and
    /// flying out of contact.
    type Calls = Rc<RefCell<Vec<[usize; 3]>>>;

    /// A unit that counts its calls and flies as the autopilot does.
    struct Counting(usize, Calls);

    impl Unit for Counting {
        fn fly(&mut self, on: &OnBoard, told: &mut Instruction) -> Option<Order> {
            let mut calls = self.1.borrow_mut();
            calls[self.0][0] += 1;
            if on.flying() {
                calls[self.0][if on.in_contact() { 1 } else { 2 }] += 1;
            }
            Autopilot.fly(on, told)
        }
    }

    /// A unit that always flies home, whatever it was told, in contact or not.
    struct Recall;

    impl Unit for Recall {
        fn fly(&mut self, _: &OnBoard, told: &mut Instruction) -> Option<Order> {
            told.decide(Order::Home);
            told.order
        }
    }

    fn commander() -> Commander {
        Commander::new(Rules::default()).with_lookahead(false)
    }

    #[test]
    fn a_unit_runs_on_every_step_for_every_drone_in_contact_or_not() {
        let rules = Rules::default();
        let calls: Calls = Rc::new(RefCell::new(vec![[0; 3]; 2 * rules.drones]));
        let units = (0..2 * rules.drones).map(|i| Box::new(Counting(i, calls.clone())) as Box<dyn Unit>).collect();
        let mut m = Match::with_units(rules, 1, units);
        // Blue's first drone flies in a radio shadow; the others take off and fly in contact.
        let shadowed = put_blue(&mut m, true);
        let steps = 200;
        for _ in 0..steps {
            m.step_with(&mut Directing(Silent), &mut Directing(Silent)).unwrap();
        }
        let calls = calls.borrow();
        assert!(calls.iter().all(|c| c[0] == steps), "each drone's unit ran on every step: {calls:?}");
        assert!(calls[shadowed][2] > 50, "a unit flying out of contact runs: {:?}", calls[shadowed]);
        let linked: usize = calls.iter().enumerate().filter(|(i, _)| *i != shadowed).map(|(_, c)| c[1]).sum();
        assert!(linked > 50, "units flying in contact run too: {calls:?}");
    }

    #[test]
    fn a_roster_of_default_units_plays_the_game_that_play_does() {
        let rules = Rules::default();
        let by_roster = play_roster(rules, Roster::of_captains(&rules, commander(), commander()), 4).unwrap();
        assert_eq!(by_roster, play_with(rules, &mut commander(), &mut commander(), 4).unwrap());
    }

    #[test]
    fn a_roster_gives_a_team_an_advisor_that_is_late_in_game_time() {
        use recreation_towers::Lookahead;
        let rules = Rules::default();
        let bare = || Commander::new(rules).with_lookahead(false);
        let thinking = || Commander::new(rules);
        let play = |roster: Result<Roster<'_>, String>| play_roster(rules, roster.unwrap(), 6).unwrap();
        // No delay: the lookahead as an advisor is the commander that thinks ahead.
        let at_once = Roster::of_captains(&rules, bare(), bare()).with_advisor(Team::Blue, Lookahead::new(rules), 0.0);
        let by_default = Roster::of_captains(&rules, thinking(), bare());
        assert_eq!(play(at_once), play(Ok(by_default)));
        // Late, it is another game, and the same game each time.
        let late = || Roster::of_captains(&rules, bare(), bare()).with_advisor(Team::Blue, Lookahead::new(rules), 7.0);
        assert_eq!(play(late()), play(late()));
        // A commander that takes no advice says so.
        struct Deaf;
        impl Command for Deaf {
            fn decide(&mut self, _: &TeamView) -> Result<Vec<Directive>, String> {
                Ok(vec![])
            }
        }
        let deaf = Roster::new(&rules, Deaf, bare(), |_, _| Box::new(Autopilot));
        assert!(deaf.with_advisor(Team::Blue, Lookahead::new(rules), 0.0).is_err());
    }

    /// Plays Blue's commander against Red's, with `unit(team, k)` for each drone.
    fn mixed(seed: u64, unit: impl FnMut(Team, usize) -> Box<dyn Unit>) -> TowersResult {
        let rules = Rules::default();
        play_roster(rules, Roster::new(&rules, commander(), commander(), unit), seed).unwrap()
    }

    fn default_units(_: Team, _: usize) -> Box<dyn Unit> {
        Box::new(Autopilot)
    }

    #[test]
    fn the_two_teams_can_fly_different_units() {
        // Blue's drones on the autopilot; Red's go home when one enemy is near, as they take a tower.
        let red_edge = |t: Team, _| -> Box<dyn Unit> {
            if t == Team::Blue { Box::new(Autopilot) } else { Box::new(EdgeUnit::new(t, Outnumbered { n: 1 })) }
        };
        let mut differs = 0;
        for seed in 1..=6 {
            let (a, b) = (mixed(seed, red_edge), mixed(seed, red_edge));
            assert_eq!(a, b, "the same seed plays the same game");
            differs += (a != mixed(seed, default_units)) as usize;
        }
        assert!(differs > 0, "Red's unit never changed a game");
    }

    #[test]
    fn one_drone_can_fly_a_unit_unlike_its_team_mates() {
        // Blue's first drone ignores its orders and flies home; its team-mates fly them.
        let recall = |t: Team, k: usize| -> Box<dyn Unit> {
            if (t, k) == (Team::Blue, 0) { Box::new(Recall) } else { Box::new(Autopilot) }
        };
        let (a, b) = (mixed(2, recall), mixed(2, recall));
        assert_eq!(a, b);
        assert_ne!(a, mixed(2, default_units), "the drone that flew home changed the game");
    }

    #[test]
    fn a_roster_can_swap_the_unit_of_one_drone() {
        let rules = Rules::default();
        let play = || {
            let roster = Roster::of_captains(&rules, commander(), commander()).with_unit(&rules, Team::Red, 1, Recall);
            play_roster(rules, roster, 2).unwrap()
        };
        assert_eq!(play(), play());
        assert_ne!(play(), play_with(rules, &mut commander(), &mut commander(), 2).unwrap());
    }

    #[test]
    fn an_old_reply_with_no_queue_is_read_and_a_queue_comes_with_the_order() {
        let old: Vec<Reply> = serde_json::from_str(r#"[[0,"Hold"],[3,{"Take":2}]]"#).unwrap();
        assert_eq!(old, vec![Reply::Plain(0, Order::Hold), Reply::Plain(3, Order::Take(2))]);
        let queue = vec![Queued::silent(5.0, Order::Home), Queued::done(Order::Hold)];
        let new = Reply::from(&Directive::with_queue(1, Order::Take(2), queue.clone()));
        let line = serde_json::to_string(&vec![new.clone()]).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Reply>>(&line).unwrap(), vec![new]);
        // An order with no queue goes out as before.
        let plain = serde_json::to_string(&vec![Reply::from(&Directive::new(0, Order::Hold))]).unwrap();
        assert_eq!(plain, r#"[[0,"Hold"]]"#);
        assert_eq!(Directive::from(Reply::Queued(1, Order::Home, queue.clone())).queue, queue);
    }

    #[test]
    fn a_commander_served_in_a_process_sends_each_order_with_its_queue() {
        struct Queueing;
        impl Command for Queueing {
            fn decide(&mut self, _: &TeamView) -> Result<Vec<Directive>, String> {
                Ok(vec![Directive::with_queue(0, Order::Hold, vec![Queued::silent(5.0, Order::Home)])])
            }
        }
        let (to_r, mut to_w) = std::io::pipe().unwrap();
        let (from_r, from_w) = std::io::pipe().unwrap();
        std::thread::spawn(move || serve_with(BufReader::new(to_r), from_w, |_| Box::new(Queueing)));
        let mut from = BufReader::new(from_r);
        let start = ToCaptain::Start { team: Team::Blue, tuning: CommanderTuning::DEFAULT.to_array().to_vec() };
        let view = ToCaptain::View(Box::new(Game::new(Rules::default()).view(Team::Blue)));
        let mut line = String::new();
        for msg in [start, view] {
            writeln!(to_w, "{}", serde_json::to_string(&msg).unwrap()).unwrap();
            line.clear();
            from.read_line(&mut line).unwrap();
        }
        let reply: Vec<Reply> = serde_json::from_str(&line).unwrap();
        assert_eq!(reply, vec![Reply::Queued(0, Order::Hold, vec![Queued::silent(5.0, Order::Home)])]);
    }

    #[test]
    fn a_seat_process_hands_the_queues_of_its_reply_to_the_match() {
        // A shell that answers every line with one order and a queue, and one order with none.
        let reply = r#"[[0,"Hold",[{"when":{"Silent":5.0},"order":"Home"}]],[1,"Hold"]]"#;
        let script = format!("while read l; do echo '{reply}'; done");
        let mut seat = SeatProcess::spawn("sh", &["-c", &script], std::path::Path::new(".")).unwrap();
        let view = Game::new(Rules::default()).view(Team::Blue);
        let ds = Directing(&mut seat).decide(&view).unwrap();
        assert_eq!((ds[0].order, ds[1].order), (Order::Hold, Order::Hold));
        assert_eq!(ds[0].queue, vec![Queued::silent(5.0, Order::Home)]);
        assert!(ds[1].queue.is_empty());
    }
}

//! The computer commander: a team's orders, once a second, from its team's map alone.
//!
//! Its numbers are [`CommanderTuning`]: each has its default (the constant of the same name),
//! its bounds, and may be set per commander ([`Commander::with_tuning`]). This file is the one a
//! strategy that improves commanders may change; the rules, the referee, the fog and the view
//! are elsewhere.

use crate::search::Search;
use crate::{Advise, Board, Entry, Hand, Kind, Lookahead, Order, Phase, Proposal, Queued, Rules, TeamView};
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Declares the tunable numbers: for each, a constant (its default) and a field of
/// [`CommanderTuning`], with its bounds (the least and the most a tuning may set).
macro_rules! tunable {
    ($($(#[$doc:meta])* $field:ident / $name:ident = $default:expr, $lo:expr, $hi:expr;)*) => {
        $($(#[$doc])* pub const $name: f32 = $default;)*

        /// The numbers of one commander (see the constants of the same names, in capitals, for
        /// what each does).
        #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
        pub struct CommanderTuning {
            $(pub $field: f32,)*
        }

        impl CommanderTuning {
            /// The constants: how the commander plays when nothing tunes it.
            pub const DEFAULT: CommanderTuning = CommanderTuning { $($field: $name,)* };
            /// How many numbers there are.
            pub const LEN: usize = [$(stringify!($field)),*].len();
            /// Their names, in the order of [`CommanderTuning::to_array`].
            pub const NAMES: [&'static str; CommanderTuning::LEN] = [$(stringify!($field)),*];
            /// Their bounds (least, most), in the same order.
            pub const BOUNDS: [(f32, f32); CommanderTuning::LEN] = [$(($lo, $hi)),*];

            pub fn to_array(&self) -> [f32; CommanderTuning::LEN] {
                [$(self.$field),*]
            }

            /// From numbers in the order of [`CommanderTuning::NAMES`]. `None` unless each is
            /// finite and within its bounds.
            pub fn from_array(a: &[f32; CommanderTuning::LEN]) -> Option<CommanderTuning> {
                let ok = a
                    .iter()
                    .zip(CommanderTuning::BOUNDS.iter())
                    .all(|(v, (lo, hi))| v.is_finite() && *v >= *lo && *v <= *hi);
                let mut it = a.iter().copied();
                let t = CommanderTuning { $($field: it.next().unwrap_or($name),)* };
                ok.then_some(t)
            }
        }

        impl Default for CommanderTuning {
            fn default() -> CommanderTuning {
                CommanderTuning::DEFAULT
            }
        }
    };
}

tunable! {
    /// A drone behind at a contested tower for this long gives it up (s)...
    give_up / GIVE_UP = 10.0, 1.0, 120.0;
    /// ...and is not sent back to it for this long (s).
    stay_away / STAY_AWAY = 30.0, 0.0, 300.0;
    /// A held tower is in danger when the team sees an enemy drone this near it (m): two circles,
    /// so that an enemy circling the next tower (220 m away) is not.
    defend_range / DEFEND_RANGE = 120.0, 0.0, 400.0;
    /// A drone counts as behind at a contested tower when the control is more than this on the
    /// other team's side (0..1 of the bar).
    behind_by / BEHIND_BY = 0.0, 0.0, 0.9;
    /// The seconds of the refuel margin a drone in a contested circle keeps at the faster drain
    /// there, on top of the margin at the plain rate (s). 0: a contest is a war of batteries, and
    /// the side that stays wins it when the other goes home; the bingo and the plain margin still
    /// bring the drone home (15 kept the light drone out of every contest: it went home the moment
    /// it saw an enemy in the circle). 0 beat 15 in 78 % of 2000 arena games (plans/towers-ai.md).
    contest_margin / CONTEST_MARGIN = 0.0, 0.0, 30.0;
}

/// A drone flies about this fast (m/s), for the time it takes to get home.
const CRUISE: f32 = 16.0;
/// A drone goes to charge when its battery is down to the bingo level, the time to fly home and
/// this margin (s); it goes back to work when the battery is this much full.
const REFUEL_MARGIN: f32 = 15.0;
const BACK_TO_WORK: f32 = 0.9;
/// A searching drone's battery must last this long at its part (s), beyond the flight there and
/// home: it has looked once it is there.
const SEARCH_TIME: f32 = 5.0;
/// A commander takes a proposal of an advisor only if it gains more than this many points.
/// 40: with the lookahead, it beat 5 in 72 % of 2000 arena games, and 20 and 60 by less (the
/// lookahead's small model is too sure of small gains; plans/towers-ai.md). 5 had beaten 2 on 800
/// fresh seeds (plans/actors.md, step 4).
pub const ADVICE_MARGIN: f32 = 40.0;

/// A computer in a team's seat.
#[derive(Clone, Debug)]
pub struct Commander {
    rules: Rules,
    tuning: CommanderTuning,
    /// Each drone's order, by its number in the team.
    orders: Vec<Option<Order>>,
    /// How long each drone has been behind at a contested tower (s).
    behind: Vec<f32>,
    /// The tower each drone gave up, and until when (game time, s) it stays away.
    away: Vec<Option<(usize, f32)>>,
    /// Each drone is on its way to charge, or charging.
    recharging: Vec<bool>,
    /// The game time of the last decision.
    last: Option<f32>,
    /// The advisors that look at the map each time it decides, each with the delay (s of game
    /// time) between the map it is shown and the moment its proposals reach the commander. A
    /// commander with none does not think ahead.
    advisors: Vec<(Box<dyn Advise>, f32)>,
    /// What the advisors posted that is on its way: when each arrives (game time, s).
    late: Vec<(f32, Entry)>,
    /// The team's board: every entry that has arrived (`plans/advisors.md`).
    board: Board,
    /// For each advisor, the last entry on the board it was shown.
    seen: Vec<u64>,
    /// Proposals in hand, not yet taken and not yet stale.
    proposals: Vec<Proposal>,
    /// A proposal must gain more than this many points to be taken.
    advice_margin: f32,
    /// The queue that goes with the order a proposal gave a drone, while it still flies it.
    queues: Vec<Option<(Order, Vec<Queued>)>>,
    /// What the commander had in hand at its last decision (for advisors beside it).
    hand: Option<Hand>,
    /// It values a tower by the tasking it is told of (events).
    heed_taskings: bool,
    /// It brings home a drone that reports a fault it cannot work with (events).
    heed_faults: bool,
    /// The drones a person flies.
    piloted: Vec<bool>,
    /// For each piloted drone, where its pilot flies that is not its objective, and since when
    /// (game time, s).
    straying: Vec<Option<(Order, f32)>>,
    /// For each piloted drone, the decision of its pilot that the commander took as its objective,
    /// while the pilot keeps to it.
    decided: Vec<Option<Order>>,
    /// The search of a map the team does not know (scouting): made at the first decision.
    search: Option<Search>,
}

impl Commander {
    pub fn new(rules: Rules) -> Commander {
        Commander::with_tuning(rules, CommanderTuning::DEFAULT)
    }

    /// The part of the valley that drone `k` searches, by its number: `None` unless it searches.
    pub fn searching(&self, k: usize) -> Option<usize> {
        self.search.as_ref().and_then(|s| s.part(k))
    }

    pub fn with_tuning(rules: Rules, tuning: CommanderTuning) -> Commander {
        let n = rules.drones;
        Commander {
            rules,
            tuning,
            orders: vec![None; n],
            behind: vec![0.0; n],
            away: vec![None; n],
            recharging: vec![false; n],
            last: None,
            advisors: vec![],
            late: vec![],
            board: Board::default(),
            seen: vec![],
            proposals: vec![],
            advice_margin: ADVICE_MARGIN,
            queues: vec![None; n],
            hand: None,
            heed_taskings: true,
            heed_faults: true,
            piloted: vec![false; n],
            straying: vec![None; n],
            decided: vec![None; n],
            search: None,
        }
        .with_lookahead(std::env::var("SIM001_LOOKAHEAD").as_deref() != Ok("0"))
    }

    /// Thinks ahead or not: with the [`Lookahead`] advisor, at no delay, or with no advisor at all
    /// (this takes every advisor away). A commander has the lookahead unless `SIM001_LOOKAHEAD` is
    /// `0`; with it set to `blind`, the lookahead never updates its belief.
    /// The same, ignoring the taskings it is told of (to measure what heeding them is worth).
    /// The same, ignoring the faults its drones report (to measure what heeding them is worth).
    pub fn blind_to_faults(self) -> Commander {
        Commander { heed_faults: false, ..self }
    }

    pub fn blind_to_taskings(self) -> Commander {
        Commander { heed_taskings: false, ..self }
    }

    /// What tower `t` is worth each second to this commander: its kind's points, times the factor
    /// of a tasking it has been told of (running, or starting within the minute).
    fn worth(&self, view: &TeamView, t: usize) -> f32 {
        let factor = if self.heed_taskings {
            view.taskings.iter().filter(|k| k.tower == t).map(|k| k.factor).fold(1.0, f32::max)
        } else {
            1.0
        };
        self.rules.points(view.towers[t].kind) * factor
    }

    pub fn with_lookahead(mut self, on: bool) -> Commander {
        self.advisors.clear();
        self.late.clear();
        if on {
            let blind = std::env::var("SIM001_LOOKAHEAD").as_deref() == Ok("blind");
            self.advisors.push((Box::new(Lookahead::new(self.rules).blind(blind)), 0.0));
        }
        self
    }

    /// Adds an advisor. Its proposals reach the commander `delay` s of game time after the map it
    /// was shown (the map of each decision), so a slow advisor is a late one.
    pub fn with_advisor(mut self, advisor: impl Advise + 'static, delay: f32) -> Commander {
        self.advisors.push((Box::new(advisor), delay.max(0.0)));
        self
    }

    /// Adds an advisor that is already boxed (see [`Commander::with_advisor`]).
    pub fn add_advisor(&mut self, advisor: Box<dyn Advise>, delay: f32) {
        self.advisors.push((advisor, delay.max(0.0)));
    }

    /// How many advisors the commander has (none: it does not think ahead).
    pub fn advisors(&self) -> usize {
        self.advisors.len()
    }

    /// A proposal must gain more than `points` to be taken (default [`ADVICE_MARGIN`]).
    pub fn with_advice_margin(mut self, points: f32) -> Commander {
        self.advice_margin = points;
        self
    }

    /// Puts proposals in hand, as if they had just arrived: from an advisor outside this process, or
    /// one that a person accepted. The commander takes them at its next decision, or lets them go
    /// if they are stale or do not fit then.
    pub fn advise(&mut self, proposals: impl IntoIterator<Item = Proposal>) {
        for p in proposals {
            self.board.post(Entry::proposal("seat", p.clone()));
            self.proposals.push(p);
        }
    }

    /// The queue that goes with drone `k`'s order: the one a proposal gave it, while it flies that
    /// order; else none.
    pub fn advised_queue(&self, k: usize) -> Vec<Queued> {
        match (self.queues.get(k), self.order(k)) {
            (Some(Some((o, q))), Some(now)) if *o == now => q.clone(),
            _ => vec![],
        }
    }

    /// What the commander had in hand at its last decision: its orders after its own rules, the
    /// drones it may still change and the towers each must stay away from. It is what an advisor
    /// that runs beside the commander (at a seat) is shown with the map. `None` before the first
    /// decision.
    pub fn hand(&self) -> Option<&Hand> {
        self.hand.as_ref()
    }

    /// The team's board: what the advisors posted and the seat passed on, in the order it arrived.
    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn tuning(&self) -> CommanderTuning {
        self.tuning
    }

    /// Gives drone `k` an order (or none), as if the commander had given it.
    pub fn assign(&mut self, k: usize, order: Option<Order>) {
        self.orders[k] = order;
    }

    /// The drones a person flies, by their numbers in the team.
    pub fn set_piloted(&mut self, drones: Vec<usize>) {
        for (k, p) in self.piloted.iter_mut().enumerate() {
            *p = drones.contains(&k);
        }
    }

    /// Looks where each piloted drone flies (see [`pilot_intent`]). A pilot who flies to a place
    /// other than the objective for [`PILOT_GRACE`] has decided: that place is the drone's order,
    /// and the drones of the team that were sent to the same tower are free again. The decision
    /// holds while the pilot keeps to it.
    fn watch_pilots(&mut self, view: &TeamView) {
        for k in 0..self.orders.len() {
            let intent =
                if self.piloted[k] && view.drones[k].linked { pilot_intent(&self.rules, view, k) } else { None };
            if self.decided[k].is_some() && self.decided[k] != intent {
                self.decided[k] = None;
            }
            self.straying[k] = match (intent, self.straying[k]) {
                (Some(i), _) if Some(i) == self.orders[k] => None,
                (Some(i), Some((s, since))) if s == i => Some((s, since)),
                (Some(i), _) => Some((i, view.time)),
                (None, _) => None,
            };
            if let Some((i, since)) = self.straying[k]
                && view.time - since >= PILOT_GRACE
            {
                self.orders[k] = Some(i);
                self.decided[k] = Some(i);
                self.straying[k] = None;
                if let Order::Take(_) = i {
                    for (j, o) in self.orders.iter_mut().enumerate() {
                        if j != k && !self.piloted[j] && *o == Some(i) {
                            *o = None;
                        }
                    }
                }
            }
        }
    }

    /// The order drone `k` has.
    pub fn order(&self, k: usize) -> Option<Order> {
        self.orders.get(k).copied().flatten()
    }

    /// Looks at the team's map and gives every drone its order: `(drone, order)` for each.
    ///
    /// First, a tower the team holds with an enemy drone in sight near it (within [`DEFEND_RANGE`])
    /// gets the drone nearest to it, if no drone is on it already. Then the heavy drone, which
    /// counts double, goes to the spire if the team does not hold it and nobody is on it. Then the
    /// drones with nothing to do and the towers the team does not hold that nobody is on are
    /// matched greedily, the pair that wins its tower soonest first (the flight, and the capture at
    /// the drone's weight, per point the tower scores); a drone keeps its tower until the team
    /// holds it. Drones left over join the nearest tower the team does not hold. A drone that
    /// has been behind at a contested tower for [`GIVE_UP`] gives it up, and is not sent back to
    /// it for [`STAY_AWAY`].
    pub fn decide(&mut self, view: &TeamView) -> Vec<(usize, Order)> {
        // A commander blind to taskings decides, and lets its advisors look, as if it were told none.
        let unseen;
        let view = if self.heed_taskings || view.taskings.is_empty() {
            view
        } else {
            unseen = TeamView { taskings: vec![], ..view.clone() };
            &unseen
        };
        let dt = self.last.map_or(0.0, |t| (view.time - t).max(0.0));
        self.last = Some(view.time);
        self.watch_pilots(view);
        // A pilot's decision is kept: the commander does not call the drone away from it.
        let pinned: Vec<bool> = (0..self.orders.len()).map(|k| self.decided[k].is_some()).collect();
        for k in 0..self.orders.len() {
            if let Some(Order::Take(t)) = self.orders[k] {
                let tower = &view.towers[t];
                let fighting = tower.seen
                    && tower.contested
                    && tower.control * view.team.sign() < -self.tuning.behind_by
                    && view.drones[k].at.distance(tower.at) <= self.rules.circle_radius;
                self.behind[k] = if fighting { self.behind[k] + dt } else { 0.0 };
                if self.behind[k] >= self.tuning.give_up {
                    self.behind[k] = 0.0;
                    self.away[k] = Some((t, view.time + self.tuning.stay_away));
                    self.orders[k] = None;
                }
            }
        }
        let away = |k: usize, t: usize| self.away[k].is_some_and(|(a, until)| a == t && view.time < until);
        let away: Vec<Vec<bool>> =
            (0..self.orders.len()).map(|k| (0..view.towers.len()).map(|t| away(k, t)).collect()).collect();
        let (near, base) = (self.tuning.defend_range, self.rules.base(view.team));
        let ours = |t: usize| view.towers[t].holder == Some(view.team);
        let threatened =
            |t: usize| ours(t) && view.enemies.iter().any(|e| e.seen && e.at.distance(view.towers[t].at) <= near);
        // A drone out of contact gets no order: it flies the one it has, and stays out of the
        // sums below.
        let linked: Vec<bool> = view.drones.iter().map(|d| d.linked).collect();
        // A drone whose battery is low goes to charge: home, or to a depot the team holds that is
        // nearer. It is left out of the sums below until it is nearly full.
        let mut charge: Vec<Option<Order>> = vec![None; self.orders.len()];
        for d in view.drones.iter().filter(|d| d.linked && d.phase != Phase::Down) {
            let full = self.rules.battery(self.rules.class(d.k));
            if full <= 0.0 {
                self.recharging[d.k] = false;
                continue;
            }
            let home = d.at.distance(base);
            // In a tower's circle with enemies in it the battery drains faster (by their weight):
            // the margin is kept in seconds at that rate.
            let r = self.rules.circle_radius;
            let enemy: f32 = view.towers.iter().find(|t| d.at.distance(t.at) <= r).map_or(0.0, |t| {
                view.enemies
                    .iter()
                    .filter(|e| e.seen && e.at.distance(t.at) <= r)
                    .map(|e| self.rules.class(e.k).weight())
                    .sum()
            });
            let extra = self.rules.contest_drain * enemy;
            let margin = REFUEL_MARGIN + self.tuning.contest_margin * extra;
            let need = self.rules.bingo + home / CRUISE + margin;
            if self.recharging[d.k] {
                self.recharging[d.k] = d.battery < BACK_TO_WORK * full;
            } else {
                self.recharging[d.k] = d.phase == Phase::Flying && d.battery <= need;
            }
            // A drone that reports a GPS fault cannot take a tower: home for repair (a landing, where
            // there is a swap to repair it).
            if self.heed_faults && d.fault == Some(crate::FaultKind::Gps) && d.phase == Phase::Flying {
                self.recharging[d.k] = true;
                charge[d.k] = Some(if self.rules.swap_time > 0.0 { Order::Land } else { Order::Home });
                continue;
            }
            if self.recharging[d.k] {
                let depot = (0..view.towers.len())
                    .filter(|&t| view.towers[t].kind == Kind::Depot && ours(t))
                    .min_by(|&a, &b| d.at.distance(view.towers[a].at).total_cmp(&d.at.distance(view.towers[b].at)))
                    .filter(|&t| d.at.distance(view.towers[t].at) < home);
                charge[d.k] = Some(depot.map_or(Order::Home, Order::Take));
            }
        }
        let up: Vec<bool> =
            view.drones.iter().map(|d| d.phase != Phase::Down && d.linked && !self.recharging[d.k]).collect();
        // Keep the orders that still make sense.
        for (k, o) in self.orders.iter_mut().enumerate() {
            let keep = match *o {
                _ if !linked[k] || pinned[k] => true,
                Some(Order::Take(t)) => up[k] && (!ours(t) || threatened(t)),
                _ => false,
            };
            if !keep {
                *o = None;
            }
        }
        // A held tower under threat keeps the weight that wins it, the enemy's seen near it and one
        // drone's more, nearest first; the rest go to towers the team does not hold.
        for t in (0..view.towers.len()).filter(|&t| threatened(t)) {
            let at = view.towers[t].at;
            let enemy: f32 = view
                .enemies
                .iter()
                .filter(|e| e.seen && e.at.distance(at) <= near)
                .map(|e| self.rules.class(e.k).weight())
                .sum();
            let mut on_it: Vec<usize> =
                (0..self.orders.len()).filter(|&k| linked[k] && self.orders[k] == Some(Order::Take(t))).collect();
            on_it.sort_by(|&a, &b| view.drones[a].at.distance(at).total_cmp(&view.drones[b].at.distance(at)));
            let mut weight = 0.0;
            for k in on_it {
                if weight >= enemy + 1.0 {
                    self.orders[k] = None;
                } else {
                    weight += self.rules.class(k).weight();
                }
            }
        }
        let on = |orders: &[Option<Order>], t: usize| orders.contains(&Some(Order::Take(t)));
        // A drone that flies an order it took from advice keeps it: the defence does not call it
        // back (or the two would trade it at every decision the advisor sees its chance again).
        let advised: Vec<bool> = (0..self.orders.len())
            .map(|k| self.queues[k].as_ref().is_some_and(|(o, _)| self.orders[k] == Some(*o)))
            .collect();
        let nearest = |orders: &[Option<Order>], t: usize, any: bool| {
            view.drones
                .iter()
                .filter(|d| {
                    up[d.k] && !away[d.k][t] && !pinned[d.k] && (orders[d.k].is_none() || (any && !advised[d.k]))
                })
                .min_by(|a, b| a.at.distance(view.towers[t].at).total_cmp(&b.at.distance(view.towers[t].at)))
                .map(|d| d.k)
        };
        for t in (0..view.towers.len()).filter(|&t| threatened(t)) {
            if !on(&self.orders, t)
                && let Some(k) = nearest(&self.orders, t, true)
            {
                self.orders[k] = Some(Order::Take(t));
            }
        }
        // A tasking on a tower the team does not hold, and that no drone goes to, pulls the nearest
        // drone that is up from whatever it was doing.
        if self.heed_taskings {
            for task in view.taskings.iter().filter(|k| !ours(k.tower)) {
                let t = task.tower;
                // Enough weight to win it (two), from the nearest drones that can be there before
                // it ends.
                let weight = |orders: &[Option<Order>]| -> f32 {
                    (0..orders.len())
                        .filter(|&k| orders[k] == Some(Order::Take(t)))
                        .map(|k| self.rules.class(k).weight())
                        .sum()
                };
                while weight(&self.orders) < 2.0 {
                    let candidates = view.drones.iter().filter(|d| {
                        up[d.k]
                            && !away[d.k][t]
                            && !pinned[d.k]
                            && self.orders[d.k] != Some(Order::Take(t))
                            && view.time + d.at.distance(view.towers[t].at) / CRUISE < task.until - 30.0
                    });
                    let Some(d) = candidates
                        .min_by(|a, b| a.at.distance(view.towers[t].at).total_cmp(&b.at.distance(view.towers[t].at)))
                    else {
                        break;
                    };
                    self.orders[d.k] = Some(Order::Take(t));
                }
            }
        }
        // The heavy, which counts double, goes to the spire, the tower most worth fighting for.
        for t in
            (0..view.towers.len()).filter(|&t| view.towers[t].found && view.towers[t].kind == Kind::Spire && !ours(t))
        {
            if let Some(d) = view.drones.iter().find(|d| {
                self.rules.class(d.k) == crate::Class::Heavy && up[d.k] && !away[d.k][t] && self.orders[d.k].is_none()
            }) && !on(&self.orders, t)
            {
                self.orders[d.k] = Some(Order::Take(t));
            }
        }
        // Only the towers the team has found (scouting): it does not know where the others are.
        let targets: Vec<usize> = (0..view.towers.len()).filter(|&t| view.towers[t].found && !ours(t)).collect();
        // Free drones and the towers nobody is sent to are matched greedily by the time the drone
        // takes to win the tower (the flight and the capture at its weight) per point the tower
        // scores: the quickest points first. A drone is not sent where its battery cannot cover
        // the flight, the capture and the way home.
        let time = |k: usize, t: usize| {
            let tower = &view.towers[t];
            let flight = view.drones[k].at.distance(tower.at) / CRUISE;
            let need = 1.0 - tower.control * view.team.sign();
            (flight, self.rules.capture_time * need / self.rules.class(k).weight())
        };
        let lasts = |k: usize, t: usize| {
            let (flight, capture) = time(k, t);
            self.rules.battery(self.rules.class(k)) <= 0.0
                || view.drones[k].battery
                    >= self.rules.bingo + flight + capture + view.towers[t].at.distance(base) / CRUISE + REFUEL_MARGIN
        };
        let worth: Vec<f32> = (0..view.towers.len()).map(|t| self.worth(view, t)).collect();
        let cost = |k: usize, t: usize| {
            let (flight, capture) = time(k, t);
            (flight + capture) / worth[t]
        };
        loop {
            let mut best: Option<(usize, usize)> = None;
            for &t in targets.iter().filter(|&&t| !on(&self.orders, t)) {
                for k in 0..self.orders.len() {
                    if up[k]
                        && !away[k][t]
                        && self.orders[k].is_none()
                        && lasts(k, t)
                        && best.is_none_or(|(bk, bt)| cost(k, t) < cost(bk, bt))
                    {
                        best = Some((k, t));
                    }
                }
            }
            match best {
                Some((k, t)) => self.orders[k] = Some(Order::Take(t)),
                None => break,
            }
        }
        // While the team has towers to find, a drone with nothing to take searches for them: it
        // flies high to the nearest part of the valley that no drone has looked at.
        if self.rules.scouting && view.towers.iter().any(|t| !t.found) {
            let mut search = self.search.take().unwrap_or_else(|| Search::of(&self.rules, view.team));
            search.look(view.drones.iter().filter(|d| d.linked && d.phase == Phase::Flying).map(|d| d.at));
            // The drones with the least battery choose first: the near parts are the ones they reach.
            let mut free: Vec<usize> =
                (0..self.orders.len()).filter(|&k| up[k] && !pinned[k] && self.orders[k].is_none()).collect();
            free.sort_by(|&a, &b| view.drones[a].battery.total_cmp(&view.drones[b].battery));
            for k in free {
                let d = &view.drones[k];
                let reach = |p: Vec2| {
                    self.rules.battery(self.rules.class(k)) <= 0.0
                        || d.battery
                            >= self.rules.bingo
                                + (d.at.distance(p) + p.distance(base)) / CRUISE
                                + SEARCH_TIME
                                + REFUEL_MARGIN
                };
                if let Some(p) = search.assign(k, d.at, reach) {
                    self.orders[k] = Some(Order::Goto(p));
                }
            }
            self.search = Some(search);
        }
        for (k, order) in self.orders.iter_mut().enumerate().filter(|(k, o)| up[*k] && o.is_none()) {
            let at = view.drones[k].at;
            let spare = targets
                .iter()
                .filter(|&&t| !away[k][t])
                .min_by(|&&a, &&b| view.towers[a].at.distance(at).total_cmp(&view.towers[b].at.distance(at)));
            *order = spare.map(|&t| Order::Take(t));
        }
        // A drone that a person flies takes no advice: the advisors' model would fly it as ordered.
        let free: Vec<bool> =
            (0..self.orders.len()).map(|k| up[k] && charge[k].is_none() && !self.piloted[k]).collect();
        self.hand = Some(Hand { orders: self.orders.clone(), free: free.clone(), away: away.clone() });
        if !self.advisors.is_empty() || !self.late.is_empty() || !self.proposals.is_empty() {
            self.take_advice(view, free, away);
        }
        for (k, order) in charge.into_iter().enumerate() {
            if order.is_some() {
                self.orders[k] = order;
            }
        }
        // A drone given another order searches no more.
        if let Some(search) = self.search.as_mut() {
            for (k, order) in self.orders.iter().enumerate() {
                if search.part(k).is_some_and(|i| *order != Some(Order::Goto(search.point(i)))) {
                    search.release(k);
                }
            }
        }
        self.orders.iter().enumerate().filter(|(k, _)| linked[*k]).filter_map(|(k, o)| o.map(|o| (k, o))).collect()
    }

    /// Shows the advisors the map, collects the proposals that have reached the commander, and takes
    /// the best one that can be taken: not stale, gaining more than the margin, and still fitting
    /// (see [`Commander::fits`]). A proposal that is stale or does not fit is dropped; one that gains too
    /// little waits for its time to run out.
    fn take_advice(&mut self, view: &TeamView, free: Vec<bool>, away: Vec<Vec<bool>>) {
        let hand = Hand { orders: self.orders.clone(), free, away };
        // Each advisor is shown what went on the board since its last look, others' entries and
        // its own, and what it posts reaches the board after its delay.
        self.seen.resize(self.advisors.len(), 0);
        for ((advisor, delay), seen) in self.advisors.iter_mut().zip(&mut self.seen) {
            let shown = self.board.since(*seen);
            *seen = self.board.last();
            for e in advisor.look(view, &hand, shown) {
                self.late.push((view.time + *delay, e));
            }
        }
        let now = view.time;
        let (arrived, waiting): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.late).into_iter().partition(|(at, _)| *at <= now);
        self.late = waiting;
        for (_, e) in arrived {
            if let Some(p) = e.as_proposal() {
                self.proposals.push(p.clone());
            }
            self.board.post(e);
        }
        self.proposals.retain(|p| p.until >= now);
        let mut best: Option<usize> = None;
        let mut keep = vec![true; self.proposals.len()];
        // A drone sent to a tasked tower stays there: the advisors' model does not know taskings.
        let tasked = |o: Option<Order>| {
            self.heed_taskings && matches!(o, Some(Order::Take(t)) if view.taskings.iter().any(|k| k.tower == t))
        };
        for (i, p) in self.proposals.iter().enumerate() {
            if tasked(self.orders.get(p.drone).copied().flatten()) || !self.fits(p, view, &hand) {
                keep[i] = false;
            } else if p.gain > self.advice_margin && best.is_none_or(|b| p.gain > self.proposals[b].gain) {
                best = Some(i);
            }
        }
        if let Some(b) = best {
            let p = self.proposals[b].clone();
            self.board.took(now, &p);
            self.orders[p.drone] = Some(p.order);
            self.queues[p.drone] = Some((p.order, p.queue.clone()));
            for (i, q) in self.proposals.iter().enumerate() {
                keep[i] &= q.drone != p.drone;
            }
        }
        let mut keep = keep.into_iter();
        self.proposals.retain(|_| keep.next().unwrap_or(false));
    }

    /// Whether a proposal still makes sense: its drone is one of the team's and free, the order
    /// is not the one the drone has, a tower it sends the drone to is not one the drone gave up, and
    /// (for a proposal made on an earlier map) is not one the team holds now.
    fn fits(&self, p: &Proposal, view: &TeamView, hand: &Hand) -> bool {
        if p.drone >= self.orders.len() || !hand.free[p.drone] || hand.orders[p.drone] == Some(p.order) {
            return false;
        }
        match p.order {
            Order::Take(t) => {
                t < view.towers.len()
                    && !hand.away[p.drone][t]
                    && !(p.made < view.time && view.towers[t].holder == Some(view.team))
            }
            _ => true,
        }
    }
}

/// A tower within this angle of a pilot's course (degrees) is the one the pilot flies to.
pub const PILOT_CONE: f32 = 30.0;
/// A pilot slower than this (m/s) shows nothing by the course.
pub const PILOT_SLOW: f32 = 5.0;
/// A pilot who flies to a place other than the objective for this long (s) has decided: the
/// commander takes it as the objective.
pub const PILOT_GRACE: f32 = 5.0;

/// What the commander thinks the person who flies drone `k` does, from the map: the tower whose
/// circle the drone is in; else, if it flies at least [`PILOT_SLOW`], the tower (or the base) within
/// [`PILOT_CONE`] of its course that the course passes nearest. None for a drone on the ground, a slow one, or one that flies
/// toward nothing.
pub fn pilot_intent(rules: &Rules, view: &TeamView, k: usize) -> Option<Order> {
    let d = view.drones.get(k)?;
    if d.phase != Phase::Flying {
        return None;
    }
    if let Some(t) = view.towers.iter().position(|t| t.found && d.at.distance(t.at) <= rules.circle_radius) {
        return Some(Order::Take(t));
    }
    if d.vel.length() < PILOT_SLOW {
        return None;
    }
    let course = d.vel.normalize();
    let places = view.towers.iter().enumerate().filter(|(_, tw)| tw.found).map(|(t, tw)| (Order::Take(t), tw.at));
    let places = places.chain(std::iter::once((Order::Home, rules.base(view.team))));
    // How near the course passes each place in the cone; of two it passes as near (within half a
    // circle), the nearer place: the drone gets there first.
    let tie = rules.circle_radius / 2.0;
    places
        .filter_map(|(o, at)| {
            let to = at - d.at;
            let off = course.angle_to(to.normalize_or_zero()).abs();
            (to.length() > 1.0 && off.to_degrees() <= PILOT_CONE).then_some((o, to.length() * off.sin(), to.length()))
        })
        .min_by(|a, b| if (a.1 - b.1).abs() < tie { a.2.total_cmp(&b.2) } else { a.1.total_cmp(&b.1) })
        .map(|(o, _, _)| o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Game, Team};
    use glam::Vec2;

    fn decide(c: &mut Commander, g: &Game) -> Vec<Option<Order>> {
        c.decide(&g.view(Team::Blue));
        (0..3).map(|k| c.order(k)).collect()
    }

    /// Blue's second drone flying at 50 m from `at` with velocity `vel`.
    fn flying(at: Vec2, vel: Vec2) -> Game {
        let mut g = Game::new(Rules::default());
        let i = g.drone(Team::Blue, 1);
        (g.drones[i].at, g.drones[i].alt, g.drones[i].vel, g.drones[i].phase) = (at, 50.0, vel, Phase::Flying);
        g
    }

    #[test]
    fn a_pilot_who_flies_toward_a_tower_goes_to_it() {
        let g = Game::new(Rules::default());
        let (east, from) = (g.tower("east"), Vec2::new(-300.0, 0.0));
        let toward = (g.towers[east].at - from).normalize() * 20.0;
        let g = flying(from, toward);
        assert_eq!(pilot_intent(&g.rules, &g.view(Team::Blue), 1), Some(Order::Take(east)));
        // 25 degrees off the course is still toward it; 40 is not.
        let off = |deg: f32| Vec2::from_angle(deg.to_radians()).rotate(toward);
        let g = flying(from, off(25.0));
        assert_eq!(pilot_intent(&g.rules, &g.view(Team::Blue), 1), Some(Order::Take(east)));
        let g = flying(from, Vec2::new(0.0, 20.0));
        assert_ne!(pilot_intent(&g.rules, &g.view(Team::Blue), 1), Some(Order::Take(east)));
    }

    #[test]
    fn a_pilot_in_the_circle_of_a_tower_takes_it() {
        let g = Game::new(Rules::default());
        let west = g.tower("west");
        let g = flying(g.towers[west].at + Vec2::new(30.0, 0.0), Vec2::new(0.0, 15.0));
        assert_eq!(pilot_intent(&g.rules, &g.view(Team::Blue), 1), Some(Order::Take(west)));
    }

    #[test]
    fn a_slow_drone_or_one_on_the_ground_shows_nothing() {
        let g = flying(Vec2::new(-300.0, 0.0), Vec2::new(3.0, 0.0));
        assert_eq!(pilot_intent(&g.rules, &g.view(Team::Blue), 1), None);
        let g = Game::new(Rules::default());
        assert_eq!(pilot_intent(&g.rules, &g.view(Team::Blue), 1), None);
    }

    #[test]
    fn a_pilot_who_flies_home_goes_home() {
        let g = Game::new(Rules::default());
        let base = g.rules.base(Team::Blue);
        let from = base + Vec2::new(250.0, 250.0);
        let g = flying(from, (base - from).normalize() * 20.0);
        assert_eq!(pilot_intent(&g.rules, &g.view(Team::Blue), 1), Some(Order::Home));
    }

    #[test]
    fn of_two_towers_in_front_the_pilot_goes_to_the_one_nearer_the_course() {
        let g = Game::new(Rules::default());
        let (west, centre) = (g.tower("west"), g.tower("centre"));
        let from = Vec2::new(-400.0, -60.0);
        let to_west = (g.towers[west].at - from).normalize();
        let to_centre = (g.towers[centre].at - from).normalize();
        // A course a little nearer the centre than the west tower.
        let vel = (to_west + 2.0 * to_centre).normalize() * 20.0;
        let g = flying(from, vel);
        assert_eq!(pilot_intent(&g.rules, &g.view(Team::Blue), 1), Some(Order::Take(centre)));
    }

    #[test]
    fn a_pilot_who_keeps_to_a_decision_is_not_called_away_to_defend() {
        let mut g = Game::new(Rules::default());
        let (home, east) = (g.tower("Blue home"), g.tower("east"));
        let mut c = Commander::new(g.rules).with_lookahead(false);
        c.set_piloted(vec![1]);
        c.assign(1, Some(Order::Take(g.tower("west"))));
        // The pilot flies past the Blue home tower, 70 m from it, toward the east tower.
        let i = g.drone(Team::Blue, 1);
        let from = g.towers[home].at + Vec2::new(0.0, 70.0);
        let course = (g.towers[east].at - from).normalize();
        for s in 0..=6 {
            (g.drones[i].at, g.drones[i].alt) = (from + course * 2.0 * s as f32, 50.0);
            (g.drones[i].vel, g.drones[i].phase) = (course * 20.0, Phase::Flying);
            if s == 6 {
                // A Red drone near the Blue home tower: the pilot is the Blue drone nearest to it.
                let red = g.drone(Team::Red, 0);
                (g.drones[red].at, g.drones[red].alt) = (g.towers[home].at + Vec2::new(60.0, 0.0), 50.0);
                g.drones[red].phase = Phase::Flying;
                g.look();
            }
            c.decide(&g.view(Team::Blue));
            g.time += 1.0;
        }
        assert_eq!(c.order(1), Some(Order::Take(east)));
        let defenders = (0..g.rules.drones).filter(|&k| c.order(k) == Some(Order::Take(home))).count();
        assert_eq!(defenders, 1, "a different drone defends the Blue home tower");
    }

    #[test]
    fn a_drone_that_a_person_flies_is_not_free_for_advice() {
        let g = Game::new(Rules::default());
        let mut c = Commander::new(g.rules).with_lookahead(false);
        c.set_piloted(vec![1]);
        c.decide(&g.view(Team::Blue));
        let hand = c.hand().expect("a hand");
        assert!(!hand.free[1], "{:?}", hand.free);
        assert!(hand.free[0]);
    }

    #[test]
    fn after_a_decision_it_has_a_hand_for_the_advisors_beside_it() {
        let g = Game::new(Rules { drones: 3, ..Rules::default() });
        let mut c = Commander::new(g.rules).with_lookahead(false);
        assert!(c.hand().is_none(), "no hand before the first decision");
        c.decide(&g.view(Team::Blue));
        let hand = c.hand().expect("a hand");
        assert_eq!(hand.orders, (0..3).map(|k| c.order(k)).collect::<Vec<_>>());
        assert_eq!(hand.free.len(), 3);
        assert_eq!(hand.away.len(), 3);
    }

    #[test]
    fn a_tuning_goes_to_numbers_and_back_and_refuses_what_is_out_of_bounds() {
        let d = CommanderTuning::DEFAULT;
        assert_eq!(CommanderTuning::from_array(&d.to_array()), Some(d));
        assert_eq!(CommanderTuning::NAMES.len(), CommanderTuning::BOUNDS.len());
        assert!(d.to_array().iter().zip(CommanderTuning::BOUNDS).all(|(v, (lo, hi))| *v >= lo && *v <= hi));
        let mut a = d.to_array();
        a[0] = f32::NAN;
        assert_eq!(CommanderTuning::from_array(&a), None);
        a[0] = CommanderTuning::BOUNDS[0].1 + 1.0;
        assert_eq!(CommanderTuning::from_array(&a), None);
        let line = serde_json::to_string(&d).unwrap();
        assert_eq!(serde_json::from_str::<CommanderTuning>(&line).unwrap(), d);
    }

    #[test]
    fn a_tuning_changes_how_it_plays() {
        let (mut g, mut c) = fight(-0.2);
        let mut patient =
            Commander::with_tuning(g.rules, CommanderTuning { give_up: 60.0, ..CommanderTuning::DEFAULT })
                .with_lookahead(false);
        patient.assign(0, c.order(0));
        let west = Some(Order::Take(g.tower("west")));
        let mut g2 = g.clone();
        assert_ne!(play(&mut g, &mut c, 15), west);
        assert_eq!(play(&mut g2, &mut patient, 15), west);
    }

    #[test]
    fn at_the_start_it_spreads_its_drones_over_the_towers_it_can_win_soonest() {
        let g = Game::new(Rules { drones: 3, ..Rules::default() });
        let mut c = Commander::new(g.rules);
        let (west, centre, east) = (g.tower("west"), g.tower("centre"), g.tower("east"));
        let orders = c.decide(&g.view(Team::Blue));
        // The quickest win first, each drone and tower once: the centre's drone is the third.
        assert_eq!(orders, vec![(0, Order::Take(west)), (1, Order::Take(east)), (2, Order::Take(centre))]);
    }

    #[test]
    fn at_the_start_the_heavy_goes_to_the_spire() {
        let g = Game::new(Rules::default());
        let mut c = Commander::new(g.rules);
        let centre = g.tower("centre");
        assert_eq!(g.rules.class(3), crate::Class::Heavy);
        c.decide(&g.view(Team::Blue));
        assert_eq!(c.order(3), Some(Order::Take(centre)));
    }

    #[test]
    fn a_held_tower_under_threat_keeps_enough_weight_to_win_and_lets_the_rest_go() {
        // Blue holds the west tower with its three standard drones on it; one Red light drone is
        // seen near it (a weight of 0.5). Two standard drones outweigh it by more than one drone's
        // weight; the third goes for a tower Blue does not hold.
        let mut g = Game::new(Rules { drones: 3, ..Rules::default() });
        let west = g.tower("west");
        (g.towers[west].holder, g.towers[west].control) = (Some(Team::Blue), 1.0);
        let at = g.towers[west].at;
        for k in 0..3 {
            let i = g.drone(Team::Blue, k);
            g.drones[i] = crate::Drone {
                at: at + Vec2::new(10.0 * k as f32, 0.0),
                alt: 17.0,
                phase: Phase::Flying,
                ..g.drones[i]
            };
        }
        let red = g.drone(Team::Red, 0);
        g.drones[red] = crate::Drone {
            at: at + Vec2::new(0.0, 90.0),
            alt: 50.0,
            phase: Phase::Flying,
            class: crate::Class::Light,
            ..g.drones[red]
        };
        g.look();
        let mut c = Commander::new(g.rules).with_lookahead(false);
        for k in 0..3 {
            c.assign(k, Some(Order::Take(west)));
        }
        let orders = decide(&mut c, &g);
        let on = orders.iter().filter(|o| **o == Some(Order::Take(west))).count();
        assert_eq!(on, 2, "{orders:?}");
        assert!(orders.iter().all(|o| matches!(o, Some(Order::Take(_)))), "the third has a tower to take: {orders:?}");
    }

    /// Drone 0 flies over the west tower with `battery` s left; the others wait at the base.
    fn over_the_west_tower(battery: f32) -> (Game, usize) {
        let mut g = Game::new(Rules { drones: 3, ..Rules::default() });
        let west = g.tower("west");
        let i = g.drone(Team::Blue, 0);
        g.drones[i] = crate::Drone { at: g.towers[west].at, alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
        g.battery[i] = battery;
        g.reported[i] = battery;
        (g, west)
    }

    #[test]
    fn a_tasking_draws_a_drone_to_its_tower_unless_the_commander_is_blind_to_it() {
        // Over the west tower, the drone takes it; with the centre tasked (three times its points,
        // starting now), the centre is worth the flight.
        let (mut g, west) = over_the_west_tower(240.0);
        let centre = g.tower("centre");
        g.taskings = vec![crate::Tasking::at(centre, 0.0)];
        let mut c = Commander::new(g.rules).with_lookahead(false);
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Take(centre)));
        let mut blind = Commander::new(g.rules).with_lookahead(false).blind_to_taskings();
        assert_eq!(decide(&mut blind, &g)[0], Some(Order::Take(west)));
    }

    #[test]
    fn a_tasking_pulls_the_nearest_busy_drone_to_its_tower() {
        // Every drone already has a tower to take; the centre is tasked: the nearest drone goes.
        let (mut g, west) = over_the_west_tower(240.0);
        let (centre, east) = (g.tower("centre"), g.tower("east"));
        let mut c = Commander::new(g.rules).with_lookahead(false);
        let mut blind = Commander::new(g.rules).with_lookahead(false).blind_to_taskings();
        for k in [&mut c, &mut blind] {
            k.assign(0, Some(Order::Take(west)));
            k.assign(1, Some(Order::Take(east)));
            k.assign(2, Some(Order::Take(east)));
        }
        g.taskings = vec![crate::Tasking::at(centre, 30.0)];
        let orders = decide(&mut c, &g);
        assert!(orders.contains(&Some(Order::Take(centre))), "{orders:?}");
        assert!(!decide(&mut blind, &g).contains(&Some(Order::Take(centre))));
    }

    #[test]
    fn advice_does_not_move_a_drone_off_a_tasked_tower() {
        let (mut g, _) = over_the_west_tower(240.0);
        let (centre, east) = (g.tower("centre"), g.tower("east"));
        g.taskings = vec![crate::Tasking::at(centre, 30.0)];
        let mut c = Commander::new(g.rules).with_lookahead(false);
        c.assign(0, Some(Order::Take(centre)));
        c.advise([Proposal {
            drone: 0,
            order: Order::Take(east),
            queue: vec![],
            gain: 1000.0,
            until: 1e9,
            made: 0.0,
            why: Default::default(),
        }]);
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Take(centre)));
    }

    #[test]
    fn a_drone_with_a_gps_fault_is_sent_home_for_repair_unless_the_commander_is_blind_to_faults() {
        let (mut g, west) = over_the_west_tower(240.0);
        let i = g.drone(Team::Blue, 0);
        g.fail(i, crate::FaultKind::Gps);
        g.look();
        let mut c = Commander::new(g.rules).with_lookahead(false);
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Home));
        let mut blind = Commander::new(g.rules).with_lookahead(false).blind_to_faults();
        assert_eq!(decide(&mut blind, &g)[0], Some(Order::Take(west)));
    }

    #[test]
    fn a_drone_over_a_tower_is_sent_to_the_tower_it_wins_soonest() {
        // Nearest-first would send it to the centre, which is nearer the base. The west tower is
        // won in a capture time; the centre needs a long flight first.
        let (g, west) = over_the_west_tower(240.0);
        let mut c = Commander::new(g.rules);
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Take(west)));
    }

    #[test]
    fn a_drone_keeps_its_tower_until_the_team_holds_it_then_goes_on() {
        let mut g = Game::new(Rules { drones: 3, ..Rules::default() });
        let mut c = Commander::new(g.rules);
        let (west, centre) = (g.tower("west"), g.tower("centre"));
        decide(&mut c, &g);
        // The drone for the centre flies off towards it: still its order, though the west tower is
        // now nearer to it than the centre is to the others.
        let i = g.drone(Team::Blue, 2);
        g.drones[i] = crate::Drone { at: Vec2::new(-50.0, -150.0), alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
        g.step(0.1);
        assert_eq!(decide(&mut c, &g)[2], Some(Order::Take(centre)));
        // Blue takes the centre: that drone goes on to the nearest tower nobody is sent to.
        g.towers[centre].holder = Some(Team::Blue);
        g.towers[centre].control = 1.0;
        g.drones[i].at = Vec2::new(40.0, 0.0);
        g.step(0.1);
        let orders = decide(&mut c, &g);
        assert_eq!(orders[0], Some(Order::Take(west)));
        assert_eq!(orders[2], Some(Order::Take(g.tower("Red home"))));
    }

    #[test]
    fn a_crashed_drone_gets_no_order_and_the_others_keep_theirs() {
        let mut g = Game::new(Rules { drones: 3, ..Rules::default() });
        let mut c = Commander::new(g.rules);
        let before = decide(&mut c, &g);
        let i = g.drone(Team::Blue, 1);
        g.drones[i].phase = Phase::Down;
        let orders = decide(&mut c, &g);
        assert_eq!(orders, vec![before[0], None, before[2]]);
        // Back at its base, it gets the tower nobody is on.
        g.drones[i].phase = Phase::Ground;
        assert_eq!(decide(&mut c, &g)[1], Some(Order::Take(g.tower("east"))));
    }

    #[test]
    fn spare_drones_join_the_nearest_tower_the_team_does_not_hold() {
        let mut g = Game::new(Rules { drones: 3, ..Rules::default() });
        for name in ["west", "east"] {
            let t = g.tower(name);
            g.towers[t].holder = Some(Team::Blue);
            g.towers[t].control = 1.0;
        }
        g.step(0.1);
        // Two towers to take, the centre and Red's home, for three drones: the third joins the
        // nearer one.
        let orders = decide(&mut Commander::new(g.rules), &g);
        let (centre, red) = (Some(Order::Take(g.tower("centre"))), Some(Order::Take(g.tower("Red home"))));
        assert_eq!(orders, vec![centre, red, centre]);
    }

    /// Blue's first drone and Red's second fight over the west tower, with its control at
    /// `control`; Blue's commander has sent its first drone there.
    fn fight(control: f32) -> (Game, Commander) {
        let mut g = Game::new(Rules::default());
        let west = g.tower("west");
        g.towers[west].control = control;
        let at = g.towers[west].at;
        for (team, k) in [(Team::Blue, 0), (Team::Red, 1)] {
            let i = g.drone(team, k);
            g.drones[i] =
                crate::Drone { at: at + Vec2::new(0.0, 40.0), alt: 15.0, phase: Phase::Flying, ..g.drones[i] };
        }
        let mut c = Commander::new(g.rules).with_lookahead(false);
        c.assign(0, Some(Order::Take(west)));
        (g, c)
    }

    /// Decides once a second for `secs`, and returns drone 0's order.
    fn play(g: &mut Game, c: &mut Commander, secs: usize) -> Option<Order> {
        for _ in 0..secs {
            c.decide(&g.view(Team::Blue));
            g.step(1.0);
        }
        decide(c, g)[0]
    }

    #[test]
    fn a_drone_behind_in_a_fight_gives_up_after_10_seconds_and_stays_away_for_30() {
        let (mut g, mut c) = fight(-0.2);
        let west = Some(Order::Take(g.tower("west")));
        assert_eq!(play(&mut g, &mut c, 9), west, "not yet");
        let away = play(&mut g, &mut c, 2);
        assert_ne!(away, west);
        assert!(away.is_some());
        // Still behind there, but it is not sent back while it stays away.
        assert_ne!(play(&mut g, &mut c, 25), west);
    }

    #[test]
    fn a_drone_ahead_in_a_fight_stays() {
        let (mut g, mut c) = fight(0.2);
        assert_eq!(play(&mut g, &mut c, 30), Some(Order::Take(g.tower("west"))));
    }

    #[test]
    fn an_enemy_past_the_defence_range_is_no_threat() {
        let mut g = Game::new(Rules::default());
        let west = g.tower("west");
        g.towers[west].holder = Some(Team::Blue);
        g.towers[west].control = 1.0;
        // A Red drone 150 m from the west tower: in its sight (200 m), out of the defence range.
        let red = g.drone(Team::Red, 1);
        let at = g.towers[west].at + Vec2::new(0.0, 150.0);
        g.drones[red] = crate::Drone { at, alt: 50.0, phase: Phase::Flying, ..g.drones[red] };
        g.step(0.1);
        assert!(g.view(Team::Blue).enemies.iter().any(|e| e.seen));
        let orders = decide(&mut Commander::new(g.rules), &g);
        assert!(!orders.contains(&Some(Order::Take(west))), "{orders:?}");
    }

    #[test]
    fn the_nearest_drone_defends_a_held_tower_with_an_enemy_near() {
        let mut g = Game::new(Rules::default());
        let mut c = Commander::new(g.rules);
        decide(&mut c, &g);
        let home = g.tower("Blue home");
        // The drone for the west tower is nearest the home tower now.
        let i = g.drone(Team::Blue, 0);
        g.drones[i] = crate::Drone { at: Vec2::new(-400.0, -30.0), alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
        let scout = g.drone(Team::Red, 0);
        g.drones[scout] =
            crate::Drone { at: Vec2::new(-330.0, 0.0), alt: 50.0, phase: Phase::Flying, ..g.drones[scout] };
        g.step(0.1);
        let orders = decide(&mut c, &g);
        assert_eq!(orders[0], Some(Order::Take(home)));
        // The enemy goes; so does the need to defend.
        g.drones[scout].at = Vec2::new(300.0, 250.0);
        g.step(5.0);
        assert_ne!(decide(&mut c, &g)[0], Some(Order::Take(home)));
    }

    #[test]
    fn a_drone_sent_away_by_advice_is_not_called_back_to_defend_at_the_next_decision() {
        // The nearest drone defends the home tower; an advisor sends it to attack instead, and the
        // commander takes it. At the next decision the defence must not take that drone back: the
        // two would trade it every time the advisor sees the chance again, and a heavy drone that
        // turns back and forth low at a tower ends up in the trees.
        let mut g = Game::new(Rules::default());
        let mut c = bare(&g);
        decide(&mut c, &g);
        let (home, red_home) = (g.tower("Blue home"), g.tower("Red home"));
        let i = g.drone(Team::Blue, 0);
        g.drones[i] = crate::Drone { at: Vec2::new(-400.0, -30.0), alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
        let scout = g.drone(Team::Red, 0);
        g.drones[scout] =
            crate::Drone { at: Vec2::new(-330.0, 0.0), alt: 50.0, phase: Phase::Flying, ..g.drones[scout] };
        g.step(0.1);
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Take(home)), "it defends");
        c.advise([Proposal { until: 100.0, ..proposal(0, Order::Take(red_home), ADVICE_MARGIN + 3.0) }]);
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Take(red_home)), "the advice is taken");
        g.step(1.0);
        let orders = decide(&mut c, &g);
        assert_eq!(orders[0], Some(Order::Take(red_home)), "and kept: {orders:?}");
        assert!(orders[1..].contains(&Some(Order::Take(home))), "another drone defends: {orders:?}");
    }

    /// A game with the batteries on, Blue's first drone flying at `at` with `left` s of battery.
    fn tired_game(at: Vec2, left: f32) -> Game {
        let rules = Rules { light_battery: 150.0, standard_battery: 240.0, heavy_battery: 300.0, ..Rules::default() };
        let mut g = Game::new(rules);
        let i = g.drone(Team::Blue, 0);
        g.drones[i] = crate::Drone { at, alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
        g.battery[i] = left;
        g.look();
        g
    }

    #[test]
    fn a_drone_whose_battery_is_low_goes_home_and_is_sent_out_again_when_it_is_full() {
        // 300 m from its base: 19 s home, so 60 s of bingo and the margin come first.
        let mut g = tired_game(Vec2::new(-220.0, 0.0), 100.0);
        let mut c = Commander::new(g.rules);
        assert_ne!(decide(&mut c, &g)[0], Some(Order::Home), "100 s is enough");
        let i = g.drone(Team::Blue, 0);
        g.battery[i] = 80.0;
        g.look();
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Home), "80 s is not");
        // Home and part charged: it stays on the charge.
        g.battery[i] = 150.0;
        g.look();
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Home));
        g.battery[i] = 230.0;
        g.look();
        assert_ne!(decide(&mut c, &g)[0], Some(Order::Home), "nearly full: back to work");
    }

    #[test]
    fn a_drone_whose_battery_is_low_goes_to_a_depot_its_team_holds_if_that_is_nearer_than_its_base() {
        let mut g = tired_game(Vec2::new(40.0, -330.0), 40.0);
        let west = g.tower("west");
        g.towers[west].holder = Some(Team::Blue);
        g.towers[west].control = 1.0;
        g.look();
        let mut c = Commander::new(g.rules);
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Take(west)));
        // The team does not hold it any more: home.
        g.towers[west].holder = None;
        g.towers[west].control = 0.0;
        g.look();
        let mut c = Commander::new(g.rules);
        assert_eq!(decide(&mut c, &g)[0], Some(Order::Home));
    }

    #[test]
    fn a_game_with_no_batteries_never_sends_a_drone_to_charge() {
        let g = tired_game(Vec2::new(-220.0, 0.0), 0.0);
        let mut g = g;
        g.rules = Rules::default().without_batteries();
        let mut c = Commander::new(g.rules);
        assert_ne!(decide(&mut c, &g)[0], Some(Order::Home));
    }

    /// An advisor that proposes the same thing on every map.
    #[derive(Clone, Debug)]
    struct Fixed(Proposal);

    impl Advise for Fixed {
        fn advise(&mut self, view: &TeamView, _: &Hand) -> Vec<Proposal> {
            vec![Proposal { made: view.time, until: view.time + 5.0, ..self.0.clone() }]
        }

        fn clone_box(&self) -> Box<dyn Advise> {
            Box::new(self.clone())
        }
    }

    /// An advisor that posts nothing and writes down what it was shown at each look.
    #[derive(Clone, Debug, Default)]
    struct Reader(std::sync::Arc<std::sync::Mutex<Vec<Shown>>>);

    /// The entries an advisor was shown at one look: their ids and authors.
    type Shown = Vec<(u64, String)>;

    impl Advise for Reader {
        fn look(&mut self, _: &TeamView, _: &Hand, board: &[Entry]) -> Vec<Entry> {
            self.0.lock().unwrap().push(board.iter().map(|e| (e.id, e.author.clone())).collect());
            vec![]
        }

        fn name(&self) -> String {
            "reader".into()
        }

        fn clone_box(&self) -> Box<dyn Advise> {
            Box::new(self.clone())
        }
    }

    #[test]
    fn an_advisor_is_shown_what_the_others_posted_since_its_last_look() {
        let g = Game::new(Rules::default());
        let red_home = Order::Take(g.tower("Red home"));
        let reader = Reader::default();
        let shown = reader.0.clone();
        let mut c = bare(&g).with_advisor(Fixed(proposal(0, red_home, 2.0)), 0.0).with_advisor(reader, 0.0);
        c.decide(&g.view(Team::Blue));
        c.decide(&g.view(Team::Blue));
        c.decide(&g.view(Team::Blue));
        let shown = shown.lock().unwrap().clone();
        // The first look: nothing on the board yet. Then each time the proposal the other advisor
        // posted at the decision before, and only that (not what it was shown already).
        assert_eq!(shown, vec![vec![], vec![(1, "advisor".to_string())], vec![(2, "advisor".to_string())]]);
        let board = c.board().entries();
        assert_eq!(board.len(), 3);
        assert_eq!(board[0].as_proposal().map(|p| p.order), Some(red_home));
        assert_eq!(c.board().since(2).len(), 1);
    }

    #[test]
    fn what_a_seat_passes_on_goes_on_the_board_too() {
        let g = Game::new(Rules::default());
        let mut c = bare(&g);
        c.advise([proposal(0, Order::Take(g.tower("Red home")), ADVICE_MARGIN + 3.0)]);
        assert_eq!(c.board().entries().iter().map(|e| (e.id, e.author.as_str())).collect::<Vec<_>>(), [(1, "seat")]);
        assert_eq!(c.board().in_force(5.0).count(), 1);
        assert_eq!(c.board().in_force(11.0).count(), 0, "a proposal holds until its time");
    }

    /// A game 12 s in, Blue's hand from a commander's first decision, and the map.
    fn twelve_seconds_in() -> (Game, Hand, TeamView) {
        let mut g = Game::new(Rules::default());
        for _ in 0..120 {
            g.step(0.1);
        }
        let mut c = bare(&g);
        let view = g.view(Team::Blue);
        c.decide(&view);
        (g, c.hand().unwrap().clone(), view)
    }

    fn intent_of(author: &str, at: f32, aims: Vec<crate::Aim>) -> Entry {
        Entry {
            id: 1,
            author: author.into(),
            made: at,
            until: at + 60.0,
            confidence: 1.0,
            kind: crate::EntryKind::Intent(crate::Intent { aims, why: "test".into() }),
        }
    }

    fn proposed(e: &[Entry]) -> Option<Proposal> {
        e.iter().find_map(|e| e.as_proposal().cloned())
    }

    #[test]
    fn a_lookahead_follows_the_intent_on_the_board() {
        let (g, hand, view) = twelve_seconds_in();
        let rules = g.rules;
        let towers = view.towers.len();
        let mut alone = Lookahead::new(rules);
        let first = proposed(&alone.look(&view, &hand, &[])).expect("a move on its own");
        let t0 = match first.order {
            Order::Take(t) => t,
            o => panic!("{o:?}"),
        };
        // Told to leave that tower, it proposes another (or nothing), not that one.
        let mut aims = vec![crate::Aim::Open; towers];
        aims[t0] = crate::Aim::Leave;
        let mut told = Lookahead::new(rules).following(FOLLOW_FOR_TESTS, FOLLOW_FOR_TESTS);
        let moved = proposed(&told.look(&view, &hand, &[intent_of("deep", view.time, aims)]));
        assert_ne!(moved.as_ref().map(|p| p.order), Some(Order::Take(t0)), "{moved:?}");
        // Told to take another tower it may send a drone to, it proposes that, says whose intent
        // it follows, and reports the model's gain, not the bias.
        let other = (0..towers).find(|&t| t != t0 && view.towers[t].holder != Some(Team::Blue)).unwrap();
        let mut aims = vec![crate::Aim::Open; towers];
        aims[other] = crate::Aim::Take(1.0);
        let mut told = Lookahead::new(rules).following(FOLLOW_FOR_TESTS, FOLLOW_FOR_TESTS);
        let p = proposed(&told.look(&view, &hand, &[intent_of("deep", view.time, aims.clone())])).unwrap();
        assert_eq!(p.order, Order::Take(other));
        assert!(p.why.contains("deep's intent"), "{}", p.why);
        assert!(p.gain < FOLLOW_FOR_TESTS / 2.0, "the gain is the model's: {}", p.gain);
        // An intent that no longer holds is not followed.
        let mut stale = intent_of("deep", view.time - 100.0, aims);
        stale.until = view.time - 1.0;
        let mut late = Lookahead::new(rules).following(FOLLOW_FOR_TESTS, FOLLOW_FOR_TESTS);
        assert_eq!(proposed(&late.look(&view, &hand, &[stale])).map(|p| p.order), Some(first.order));
    }

    #[test]
    fn a_lookahead_draws_other_futures_in_another_game() {
        // Two games that differ only in where the drones have got to by the first look: the key
        // the belief is seeded with differs, so its draws do too.
        let (_, _, view) = twelve_seconds_in();
        let mut moved = view.clone();
        moved.drones[0].at.x += 1.0;
        assert_ne!(crate::advice::game_key(&view), crate::advice::game_key(&moved));
        assert_eq!(crate::advice::game_key(&view), crate::advice::game_key(&view.clone()));
    }

    /// A bias that outweighs any gain in these games.
    const FOLLOW_FOR_TESTS: f32 = 1000.0;

    #[test]
    fn the_deep_thinker_posts_an_intent_and_no_orders() {
        let (g, hand, view) = twelve_seconds_in();
        let mut deep = crate::Deep::new(g.rules);
        let said = deep.look(&view, &hand, &[]);
        assert_eq!(said.len(), 1, "{said:?}");
        let e = &said[0];
        assert_eq!((e.author.as_str(), e.made, e.until), ("deep", view.time, view.time + crate::advice::DEEP_HOLDS));
        let intent = e.as_intent().expect("an intent");
        assert_eq!(intent.aims.len(), view.towers.len());
        for (t, a) in intent.aims.iter().enumerate() {
            if view.towers[t].holder == Some(Team::Blue) {
                assert_eq!(*a, crate::Aim::Open, "a tower Blue holds is not one to take");
            }
            // A tower to leave is one the commander sends a drone to.
            if *a == crate::Aim::Leave {
                assert!(hand.orders.contains(&Some(Order::Take(t))), "{intent:?} {:?}", hand.orders);
            }
        }
        assert!(!intent.why.is_empty());
        // It thinks again only after its time.
        assert!(deep.look(&view, &hand, &[]).is_empty());
    }

    fn proposal(drone: usize, order: Order, gain: f32) -> Proposal {
        Proposal { drone, order, queue: vec![], gain, made: 0.0, until: 10.0, why: "test".into() }
    }

    fn bare(g: &Game) -> Commander {
        Commander::new(g.rules).with_lookahead(false)
    }

    #[test]
    fn a_proposal_with_enough_gain_is_taken() {
        let g = Game::new(Rules::default());
        let red_home = Order::Take(g.tower("Red home"));
        let mut c = bare(&g);
        c.advise([proposal(0, red_home, ADVICE_MARGIN + 3.0)]);
        c.decide(&g.view(Team::Blue));
        assert_eq!(c.order(0), Some(red_home));
    }

    #[test]
    fn a_proposal_that_gains_little_is_not_taken() {
        let g = Game::new(Rules::default());
        let mut c = bare(&g);
        c.advise([proposal(0, Order::Take(g.tower("Red home")), ADVICE_MARGIN)]);
        let advised = c.decide(&g.view(Team::Blue));
        assert_eq!(advised, bare(&g).decide(&g.view(Team::Blue)));
    }

    #[test]
    fn a_stale_proposal_is_not_taken() {
        let mut g = Game::new(Rules::default());
        let red_home = Order::Take(g.tower("Red home"));
        let mut c = bare(&g);
        c.decide(&g.view(Team::Blue));
        let before = c.order(0);
        g.step(10.0);
        c.advise([Proposal { made: 0.0, until: 5.0, ..proposal(0, red_home, ADVICE_MARGIN + 4.0) }]);
        c.decide(&g.view(Team::Blue));
        assert_eq!(c.order(0), before);
    }

    #[test]
    fn a_proposal_for_a_drone_that_is_not_free_is_dropped() {
        let mut g = Game::new(Rules::default());
        let red_home = Order::Take(g.tower("Red home"));
        let i = g.drone(Team::Blue, 0);
        g.drones[i].phase = Phase::Down;
        let mut c = bare(&g);
        c.advise([proposal(0, Order::Hold, ADVICE_MARGIN + 4.0), proposal(99, red_home, ADVICE_MARGIN + 4.0)]);
        c.decide(&g.view(Team::Blue));
        assert_ne!(c.order(0), Some(Order::Hold));
        // It is not kept for later either: the drone is up again, and the proposal is gone.
        g.drones[i].phase = Phase::Ground;
        c.decide(&g.view(Team::Blue));
        assert_ne!(c.order(0), Some(Order::Hold));
    }

    #[test]
    fn a_proposal_made_on_an_old_map_is_not_taken_for_a_tower_that_the_team_holds_now() {
        let mut g = Game::new(Rules::default());
        let west = g.tower("west");
        let mut c = bare(&g);
        c.decide(&g.view(Team::Blue));
        g.step(1.0);
        g.towers[west].holder = Some(Team::Blue);
        g.towers[west].control = 1.0;
        g.look();
        c.advise([proposal(1, Order::Take(west), ADVICE_MARGIN + 4.0)]);
        c.decide(&g.view(Team::Blue));
        assert_ne!(c.order(1), Some(Order::Take(west)));
    }

    #[test]
    fn the_best_proposal_is_taken_first_and_one_at_a_decision() {
        let g = Game::new(Rules::default());
        let (a, b) = (Order::Take(g.tower("Red home")), Order::Take(g.tower("east")));
        let mut c = bare(&g);
        c.advise([
            proposal(0, a, ADVICE_MARGIN + 2.0),
            proposal(0, b, ADVICE_MARGIN + 4.0),
            proposal(2, Order::Hold, ADVICE_MARGIN + 1.0),
        ]);
        c.decide(&g.view(Team::Blue));
        assert_eq!((c.order(0), c.order(2) == Some(Order::Hold)), (Some(b), false));
        c.decide(&g.view(Team::Blue));
        assert_eq!(c.order(2), Some(Order::Hold));
    }

    #[test]
    fn a_taken_proposal_gives_its_queue_to_the_drone() {
        let g = Game::new(Rules::default());
        let red_home = Order::Take(g.tower("Red home"));
        let mut c = bare(&g);
        let q = vec![Queued::done(Order::Home)];
        c.advise([Proposal { queue: q.clone(), ..proposal(0, red_home, ADVICE_MARGIN + 3.0) }]);
        c.decide(&g.view(Team::Blue));
        assert_eq!(c.advised_queue(0), q);
        assert!(c.advised_queue(1).is_empty());
    }

    #[test]
    fn an_advisor_that_is_late_is_taken_when_its_proposal_arrives() {
        let mut g = Game::new(Rules::default());
        let red_home = Order::Take(g.tower("Red home"));
        let mut c = bare(&g).with_advisor(Fixed(proposal(0, red_home, ADVICE_MARGIN + 3.0)), 3.0);
        for _ in 0..3 {
            c.decide(&g.view(Team::Blue));
            assert_ne!(c.order(0), Some(red_home), "at {}", g.time);
            g.step(1.0);
        }
        c.decide(&g.view(Team::Blue));
        assert_eq!(c.order(0), Some(red_home));
    }

    #[test]
    fn an_advisor_with_no_delay_is_taken_at_once_and_one_that_is_later_than_its_proposal_lasts_is_not() {
        let mut g = Game::new(Rules::default());
        let red_home = Order::Take(g.tower("Red home"));
        let mut now = bare(&g).with_advisor(Fixed(proposal(0, red_home, ADVICE_MARGIN + 3.0)), 0.0);
        now.decide(&g.view(Team::Blue));
        assert_eq!(now.order(0), Some(red_home));
        // Good for 5 s, and 8 s late: stale when it arrives.
        let mut late = bare(&g).with_advisor(Fixed(proposal(0, red_home, ADVICE_MARGIN + 3.0)), 8.0);
        for _ in 0..30 {
            late.decide(&g.view(Team::Blue));
            assert_ne!(late.order(0), Some(red_home), "at {}", g.time);
            g.step(1.0);
        }
    }

    #[test]
    fn the_lookahead_as_an_advisor_is_the_commander_that_thinks_ahead() {
        let mut g = Game::new(Rules::default());
        let mut inside = Commander::new(g.rules);
        let mut advised = bare(&g).with_advisor(Lookahead::new(g.rules), 0.0);
        for _ in 0..120 {
            let view = g.view(Team::Blue);
            let (a, b) = (inside.decide(&view), advised.decide(&view));
            assert_eq!(a, b, "at {}", g.time);
            g.step(1.0);
        }
    }
}

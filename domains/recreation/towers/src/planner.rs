//! A captain that plans the whole team (plans/towers-events.md, "the captain these events call
//! for"): the default commander gives each drone its orders (recharging, landing, defence), and
//! every few seconds the planner looks for a better plan for the team in the lookahead's model of
//! the game, which knows when each tasking runs: the best change of one drone's order, then the
//! best change of another on top of it, up to three a decision, each kept only if the model's
//! futures say it gains. A drone that reports a GPS fault is left to the commander (it cannot take
//! a tower). The model has no sight: a front is not in it.

use crate::lookahead::{Model, change_gains};
use crate::{Belief, Commander, FaultKind, Order, Phase, Rules, TeamView};

/// How often the planner looks again (s), how far ahead (s), how many changes a decision, and what
/// a change must gain in the model (points) to be made. The margin and horizon were chosen on 60
/// seeds (10 to 20 points at 45 s all beat the commander by about +0.4; 3 points, or 90 s, lost),
/// and judged on others (plans/towers-events-results.md).
pub const REPLAN: f32 = 5.0;
pub const PLAN_HORIZON: f32 = 45.0;
pub const CHANGES: usize = 3;
pub const PLAN_MARGIN: f32 = 15.0;
/// How long a change the planner made stands (s), unless the commander takes the drone back.
pub const KEEP: f32 = 30.0;

pub struct Planner {
    rules: Rules,
    commander: Commander,
    belief: Option<Belief>,
    /// The changes it made: for each drone, the order and until when it stands.
    plan: Vec<Option<(Order, f32)>>,
    next: f32,
    /// It plans with the taskings it is told of; blind, it plans as if there were none.
    heed: bool,
    /// What a change must gain (points), and how far ahead it looks (s).
    margin: f32,
    horizon: f32,
    /// Its model has tag risk (with this many points for a lost drone), and sees the fronts' forecast.
    tags: Option<f32>,
    fronts: bool,
}

impl Planner {
    pub fn new(rules: Rules) -> Planner {
        Planner {
            rules,
            commander: Commander::new(rules).with_lookahead(false).blind_to_taskings(),
            belief: None,
            plan: vec![None; rules.drones],
            next: 0.0,
            heed: true,
            margin: PLAN_MARGIN,
            horizon: PLAN_HORIZON,
            tags: None,
            fronts: true,
        }
    }

    /// The same, its model with tag risk: a lost drone costs `loss` points.
    pub fn with_tags(self, loss: f32) -> Planner {
        Planner { tags: Some(loss), ..self }
    }

    /// The same, planning as if no front were forecast (to measure what the fronts are worth).
    pub fn blind_to_fronts(self) -> Planner {
        Planner { fronts: false, ..self }
    }

    /// The same, with this margin (points) and horizon (s).
    pub fn tuned(self, margin: f32, horizon: f32) -> Planner {
        Planner { margin, horizon, ..self }
    }

    /// The same, planning as if no tasking were told (to measure what heeding them is worth).
    pub fn blind(self) -> Planner {
        Planner { heed: false, ..self }
    }

    pub fn decide(&mut self, view: &TeamView) -> Vec<(usize, Order)> {
        let mut orders = self.commander.decide(view);
        let n = view.drones.len();
        // What it plans with: the view, without the taskings if it is blind to them.
        let mut seen = view.clone();
        if !self.heed {
            seen.taskings.clear();
        }
        if !self.fronts {
            seen.fronts.clear();
        }
        let belief = self.belief.get_or_insert_with(|| Belief::new(self.rules, view.team));
        belief.update(&seen);
        let base: Vec<Option<Order>> = (0..n).map(|k| orders.iter().find(|(j, _)| *j == k).map(|&(_, o)| o)).collect();
        // A drone it may move: in contact, up, working (taking a tower, or idle), and able to take one.
        let free: Vec<bool> = (0..n)
            .map(|k| {
                let d = &view.drones[k];
                d.linked
                    && d.phase != Phase::Down
                    && d.fault != Some(FaultKind::Gps)
                    && matches!(base[k], Some(Order::Take(_)) | None)
            })
            .collect();
        for (k, p) in self.plan.iter_mut().enumerate().take(n) {
            if p.is_some_and(|(_, until)| until <= view.time || !free[k]) {
                *p = None;
            }
        }
        if view.time >= self.next {
            self.next = view.time + REPLAN;
            let mut current: Vec<Option<Order>> = (0..n).map(|k| self.plan[k].map(|p| p.0).or(base[k])).collect();
            let mut hold = vec![false; n];
            let away = vec![vec![false; view.towers.len()]; n];
            let model = Model {
                horizon: self.horizon,
                tags: self.tags.is_some(),
                loss: self.tags.unwrap_or(0.0),
                ..Model::default()
            };
            for _ in 0..CHANGES {
                let gains = change_gains(&self.rules, &seen, &current, &free, &hold, &away, belief, model);
                let best = gains.into_iter().filter(|(_, g)| g.is_finite()).max_by(|a, b| a.1.total_cmp(&b.1));
                let Some(((k, t), gain)) = best else { break };
                if gain <= self.margin {
                    break;
                }
                current[k] = Some(Order::Take(t));
                hold[k] = true;
                self.plan[k] = Some((Order::Take(t), view.time + KEEP));
            }
        }
        for (k, o) in orders.iter_mut() {
            if let Some((p, _)) = self.plan[*k] {
                *o = p;
            }
        }
        for (k, p) in self.plan.iter().enumerate() {
            if let Some((p, _)) = p
                && view.drones[k].linked
                && !orders.iter().any(|(j, _)| *j == k)
            {
                orders.push((k, *p));
            }
        }
        orders
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Drone, Game, Tasking, Team};
    use glam::Vec2;

    /// Blue's drones flying over the field between the base and the centre, the west tower tasked
    /// from now.
    fn tasked() -> (Game, usize) {
        let mut g = Game::new(Rules::v4());
        let west = g.tower("west");
        for k in 0..5 {
            let i = g.drone(Team::Blue, k);
            g.drones[i] = Drone {
                at: Vec2::new(-250.0, -60.0 + 30.0 * k as f32),
                alt: 50.0,
                phase: Phase::Flying,
                ..g.drones[i]
            };
        }
        g.taskings = vec![Tasking::at(west, 0.0)];
        g.look();
        (g, west)
    }

    fn weight_to(p: &mut Planner, g: &Game, t: usize) -> f32 {
        p.decide(&g.view(Team::Blue))
            .iter()
            .filter(|&&(_, o)| o == Order::Take(t))
            .map(|&(k, _)| g.rules.class(k).weight())
            .sum()
    }

    #[test]
    fn with_no_margin_the_planner_sends_more_weight_to_a_tasked_tower_than_a_blind_one() {
        // With the margin, whether the second drone is worth it is the model's call; with none,
        // the tasking is what makes the difference.
        let (g, west) = tasked();
        let heed = weight_to(&mut Planner::new(g.rules).tuned(0.0, PLAN_HORIZON), &g, west);
        let blind = weight_to(&mut Planner::new(g.rules).tuned(0.0, PLAN_HORIZON).blind(), &g, west);
        assert!(heed > blind, "heeding {heed}, blind {blind}");
    }

    #[test]
    fn a_change_stands_between_plans() {
        let (mut g, west) = tasked();
        let mut p = Planner::new(g.rules);
        let first = weight_to(&mut p, &g, west);
        g.time += 1.0;
        assert_eq!(weight_to(&mut p, &g, west), first, "a second later, before it plans again");
    }

    #[test]
    fn a_drone_that_reports_a_gps_fault_is_not_given_a_tower() {
        let (mut g, _) = tasked();
        for k in 0..5 {
            let i = g.drone(Team::Blue, k);
            g.fail(i, FaultKind::Gps);
        }
        g.look();
        let orders = Planner::new(g.rules).decide(&g.view(Team::Blue));
        assert!(orders.iter().all(|&(_, o)| !matches!(o, Order::Take(_))), "{orders:?}");
    }
}

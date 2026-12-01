//! What a seat gets: its team's map of the game ([`TeamView`]), and the orders it gives.

use crate::{Bearing, Class, DroneSighting, Game, Kind, Outcome, Payload, Phase, Team, Weather};
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// What a drone is to do. The server flies it by plan.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Order {
    /// Circle the tower (by its index in the game) inside its circle.
    Take(usize),
    /// Fly to a point (north, east of the centre, m) and circle it.
    Goto(Vec2),
    /// Fly to a point and circle it this far out (m): the ground station's CIRCLE.
    Circle(Vec2, f32),
    /// Circle where it is.
    Hold,
    /// Circle over its base.
    Home,
    /// Land at its base and stay on the ground: with the battery swap (v4), a full battery after
    /// [`crate::Rules::swap_time`]. A new order takes it up again.
    Land,
    /// Fly at the enemy drone (its number in its team) to tag it (v4): to where the team last saw
    /// it, and at it once its own camera has it.
    Intercept(usize),
}

/// A tower as the team knows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TowerView {
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    pub at: Vec2,
    /// As the team last saw it.
    pub control: f32,
    pub holder: Option<Team>,
    /// Drones of both teams are in its circle (known only while the team sees it).
    pub contested: bool,
    /// The team sees it now.
    pub seen: bool,
    /// Since the team last saw it (s).
    pub age: f32,
}

/// One of the team's own drones.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnDrone {
    /// Its number in the team (0 is the first).
    pub k: usize,
    pub at: Vec2,
    pub alt: f32,
    pub vel: Vec2,
    pub phase: Phase,
    /// The order the server has for it (the referee knows none: the server fills it in).
    #[serde(default)]
    pub order: Option<Order>,
    /// The order is flown low (along the lanes, below the treetops).
    #[serde(default)]
    pub low: bool,
    /// The team hears from the drone. If not, it is in the radio shadow of an enemy tower: the
    /// position, height, speed and phase are from when the team last heard from it, it gets no
    /// order, and it sends no picture.
    #[serde(default = "in_contact")]
    pub linked: bool,
    /// The team hears its telemetry (v4: a quiet drone is linked, it hears its orders, and the team
    /// has only where it last heard from it).
    #[serde(default = "in_contact")]
    pub heard: bool,
    /// How long the team has not heard from it (s); 0 while it does.
    #[serde(default)]
    pub silent: f32,
    /// What is left of its battery (s), as the drone last said (0 if the drones have none).
    #[serde(default)]
    pub battery: f32,
    /// What it carries (v4).
    #[serde(default)]
    pub payload: Payload,
    /// Its fault, as its team last heard (events).
    #[serde(default)]
    pub fault: Option<crate::FaultKind>,
    /// The enemy sees it now: the game tells the team (`plans/game-tooling.md`, the owner's rule of
    /// 2026-11-26), as it tells the team which enemy drones the team sees.
    #[serde(default)]
    pub spotted: bool,
}

fn in_contact() -> bool {
    true
}

/// An enemy drone the team sees, or has seen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnemyDrone {
    /// Its number in its team.
    pub k: usize,
    /// What kind of drone it is (v4: a team that sees a drone sees its airframe).
    #[serde(default)]
    pub class: Option<Class>,
    /// What it carries, once it has used it (v4: a tagger that has tagged).
    #[serde(default)]
    pub payload: Option<Payload>,
    pub at: Vec2,
    pub alt: f32,
    pub vel: Vec2,
    /// The team sees it now; if not, it is where the team last saw it.
    pub seen: bool,
    /// Since the team last saw it (s).
    pub age: f32,
}

/// A team's map of the game: all a seat of that team gets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TeamView {
    pub team: Team,
    /// Since the start (s).
    pub time: f32,
    pub time_left: f32,
    /// Blue's, Red's: the scores are known to both.
    pub score: [f32; 2],
    pub outcome: Option<Outcome>,
    pub towers: Vec<TowerView>,
    pub drones: Vec<OwnDrone>,
    /// Only the enemy drones the team has seen.
    pub enemies: Vec<EnemyDrone>,
    /// The bearings the team's towers take now on loud enemy drones (v4).
    #[serde(default)]
    pub bearings: Vec<Bearing>,
    /// The weather of the game, as both teams are told it (v4).
    #[serde(default)]
    pub weather: Weather,
    /// The taskings the team has been told of (events).
    #[serde(default)]
    pub taskings: Vec<crate::Tasking>,
    /// The forecast of the weather fronts (events): told to both teams at the start.
    #[serde(default)]
    pub fronts: Vec<crate::Front>,
}

/// The umpire's word: the clock, the scores and the outcome. The same for every seat. (In the
/// field, a service that reads the drones' positions says it.)
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Umpire {
    /// Since the start (s).
    pub time: f32,
    pub time_left: f32,
    /// Blue's, Red's.
    pub score: [f32; 2],
    pub outcome: Option<Outcome>,
}

/// What the sites of a team, its towers and its base, report to it: the towers as the team knows them,
/// and the enemy drones that the sites see. The drones' own reports are not here: a ground station
/// makes those part of its map from its drones' telemetry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sites {
    pub team: Team,
    pub towers: Vec<TowerView>,
    pub enemies: Vec<EnemyDrone>,
    /// The team's drones (by their number in the team) that the enemy sees now: the game tells it.
    #[serde(default)]
    pub spotted: Vec<usize>,
}

impl Game {
    /// The umpire's word now.
    pub fn umpire(&self) -> Umpire {
        Umpire { time: self.time, time_left: self.time_left(), score: self.score, outcome: self.outcome }
    }

    /// What the sites of `team` report.
    pub fn sites(&self, team: Team) -> Sites {
        let v = self.site_view(team);
        let spotted = v.drones.iter().filter(|d| d.spotted).map(|d| d.k).collect();
        Sites { team, towers: v.towers, enemies: v.enemies, spotted }
    }

    /// What `team` knows.
    pub fn view(&self, team: Team) -> TeamView {
        self.view_from(team, &self.maps[team.index()].drones)
    }

    /// What `team` knows if its drones tell it nothing of the enemy: only what its towers and its
    /// base see. A ground station adds what its drones report.
    pub fn site_view(&self, team: Team) -> TeamView {
        self.view_from(team, &self.site_drones[team.index()])
    }

    fn view_from(&self, team: Team, seen: &[Option<DroneSighting>]) -> TeamView {
        let map = &self.maps[team.index()];
        let towers = self
            .towers
            .iter()
            .zip(&map.towers)
            .map(|(t, s)| TowerView {
                name: t.name.clone(),
                kind: t.kind,
                at: t.at,
                control: s.control,
                holder: s.holder,
                contested: s.seen && t.contested,
                seen: s.seen,
                age: self.time - s.time,
            })
            .collect();
        let n = self.rules.drones;
        let k = |i: usize| i % n;
        let drones = (0..n)
            .map(|j| {
                let i = self.drone(team, j);
                let d = &self.drones[i];
                let (linked, heard) = (!self.jammed[i], self.heard(i));
                // Out of contact, or quiet, the team has only what the drone last sent.
                let (at, alt, vel, phase) = match map.drones[i] {
                    Some(s) if !heard => (s.at, s.alt, s.vel, s.phase),
                    _ => (d.at, d.alt, d.vel, d.phase),
                };
                OwnDrone {
                    k: j,
                    at,
                    alt,
                    vel,
                    phase,
                    order: None,
                    low: false,
                    linked,
                    heard,
                    silent: self.silent[i],
                    battery: self.reported[i],
                    payload: d.payload,
                    fault: self.fault_known[i],
                    spotted: self.maps[team.other().index()].drones.get(i).copied().flatten().is_some_and(|s| s.seen),
                }
            })
            .collect();
        let enemies = self
            .drones
            .iter()
            .zip(seen)
            .enumerate()
            .filter(|(_, (d, _))| d.team != team)
            .filter_map(|(i, (_, s))| {
                s.map(|s| EnemyDrone {
                    k: k(i),
                    class: Some(self.drones[i].class),
                    payload: self.revealed[i].then_some(self.drones[i].payload),
                    at: s.at,
                    alt: s.alt,
                    vel: s.vel,
                    seen: s.seen,
                    age: self.time - s.time,
                })
            })
            .collect();
        TeamView {
            team,
            time: self.time,
            time_left: self.time_left(),
            score: self.score,
            outcome: self.outcome,
            towers,
            drones,
            enemies,
            bearings: map.bearings.clone(),
            weather: self.weather,
            taskings: self.told_taskings(),
            fronts: self.fronts.iter().map(|f| crate::Front { from: f.told_from, until: f.told_until, ..*f }).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rules;

    #[test]
    fn a_view_has_the_teams_drones_and_only_the_enemies_it_has_seen() {
        let mut g = Game::new(Rules { drones: 3, ..Rules::default() });
        let blue = g.drone(Team::Blue, 0);
        let scout = g.drone(Team::Red, 0);
        g.drones[blue].at = Vec2::ZERO;
        g.drones[blue].phase = Phase::Flying;
        g.drones[scout].at = Vec2::new(100.0, 0.0);
        g.drones[scout].phase = Phase::Flying;
        g.step(0.1);
        g.drones[scout].at = Vec2::new(300.0, 250.0);
        g.step(2.0);
        let v = g.view(Team::Blue);
        assert_eq!(v.drones.len(), 3);
        assert_eq!((v.drones[0].k, v.drones[0].at), (0, Vec2::ZERO));
        assert_eq!(v.enemies.len(), 1, "only the scout was seen");
        let e = v.enemies[0];
        assert_eq!((e.k, e.at, e.seen), (0, Vec2::new(100.0, 0.0), false), "where it was last seen");
        assert!((e.age - 2.0).abs() < 1e-3);
    }

    #[test]
    fn a_view_has_the_towers_as_the_team_last_saw_them() {
        let mut g = Game::new(Rules::default());
        let east = g.tower("east");
        g.towers[east].holder = Some(Team::Red);
        g.towers[east].control = -1.0;
        g.step(1.0);
        let v = g.view(Team::Blue);
        assert_eq!(v.towers.len(), 5);
        assert_eq!(v.towers[east].name, "east");
        assert_eq!((v.towers[east].holder, v.towers[east].seen), (None, false));
        assert!((v.towers[east].age - 1.0).abs() < 1e-3);
        assert_eq!((v.towers[0].holder, v.towers[0].seen, v.towers[0].age), (Some(Team::Blue), true, 0.0));
    }

    #[test]
    fn a_view_goes_over_the_wire_and_back() {
        let g = Game::new(Rules::default());
        let v = g.view(Team::Red);
        let line = serde_json::to_string(&v).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<TeamView>(&line).unwrap(), v);
    }
}

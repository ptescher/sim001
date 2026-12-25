//! The "Towers" section of the suite (expectations/09-towers), run with no window: the real
//! referee (`recreation_towers::Game`), with the drones put where each step says. The rules do
//! not depend on how a drone flies, so a drone here stays where it was put; the host's tests fly
//! the game with ArduPlane SITL.

use expectation_harness::{Acceptance, Bindings, RunOptions, Screenshot};
use expectation_model::Value;
use expectation_story::Status;
use glam::Vec2;
use recreation_towers::flight::{self, Plan};
use recreation_towers::ground::{Place, Season};
use recreation_towers::map::LaneName;
use recreation_towers::{
    Advice, AdviceKind, Advisor, Airframe, Belief, Class, Commander, Game, Instruction, Link, LinkFilter, Loadout,
    Order, Outcome, Payload, Phase, Posture, Proposal, Queued, Rules, Standing, Team, When,
};
use std::path::Path;

/// The referee's step (s): the host steps it with the physics, faster than this.
const DT: f32 = 0.1;
/// The height a drone circles a tower at (m).
const ALT: f32 = 50.0;
/// The Red scout: Red's first drone.
const SCOUT: usize = 0;
/// A drone that flies low, and one above the trees (m).
const LOW: f32 = 17.0;

struct World {
    game: Game,
    /// Blue's computer commander.
    blue: Commander,
    /// Blue's advisor, and what it said at its last look.
    advisor: Advisor,
    advice: Vec<Advice>,
    /// Where the steps put the first Blue drone and the Red scout, by the spec's words, and the
    /// place they put each at.
    blue_place: Option<(&'static str, Vec2)>,
    scout_place: Option<(&'static str, Vec2)>,
    /// The plan that the first Blue drone was given by its last order.
    plan: Option<Plan>,
    /// What the first Blue drone was told: its order, and its standing order.
    told: Instruction,
    /// What Blue believes about where the Red drones are, and the time it was last updated.
    belief: Belief,
    belief_at: f32,
    /// The proposal that a step put in the commander's hand, in the spec's words.
    proposed: String,
    /// The loadout that Blue chose, in the spec's words.
    loadout: (String, Loadout),
    /// A person flies the second Blue drone.
    piloted: bool,
    /// Where the bases and the towers were in the game before a new one was drawn.
    last: Option<([Vec2; 2], Vec<Vec2>)>,
    /// What the steps said of the spire on the Blue map, and of who holds it, in the spec's
    /// words: a new game (another place, another season) gets them too.
    spire_map: Option<String>,
    spire_holder: Option<String>,
}

impl World {
    fn new() -> World {
        let rules = Rules::default();
        World {
            game: Game::new(rules),
            blue: Commander::new(rules),
            advisor: Advisor::new(rules),
            advice: vec![],
            blue_place: None,
            scout_place: None,
            plan: None,
            told: Instruction::default(),
            belief: Belief::new(rules, Team::Blue),
            belief_at: 0.0,
            proposed: "none".into(),
            loadout: ("today's squad".into(), Loadout::squad(&rules)),
            piloted: false,
            last: None,
            spire_map: None,
            spire_holder: None,
        }
    }

    /// Blue drone `k`'s order, as the spec words it.
    fn order_of(&self, k: usize) -> String {
        self.say(self.blue.order(k))
    }

    /// An order, as the spec words it.
    fn say(&self, order: Option<Order>) -> String {
        match order {
            None => "none".into(),
            Some(Order::Take(t)) => format!("take the {} tower", self.game.towers[t].name),
            Some(Order::Hold) => "hold".into(),
            Some(Order::Home) => "go home".into(),
            Some(Order::Land) => "land".into(),
            Some(Order::Intercept(_)) => "intercept".into(),
            Some(Order::Goto(_)) => "go to a point".into(),
            Some(Order::Circle(..)) => "circle a point".into(),
        }
    }

    fn run(&mut self, secs: f32) {
        let blue = self.game.drone(Team::Blue, 0);
        for _ in 0..(secs / DT).round() as usize {
            self.game.step(DT);
            if self.game.time >= self.belief_at {
                self.belief_at = self.game.time + 1.0;
                self.belief.update(&self.game.view(Team::Blue));
            }
            let game = &self.game;
            self.told.tick_with(game.silent[blue], game.rules.link_timeout, game.charge(blue), game.rules.bingo, |o| {
                game.order_done(blue, o)
            });
        }
    }

    /// An instruction of a queue, as the spec words it: `ORDER after N s`, `ORDER when done` or
    /// `ORDER at N s of battery`.
    fn parse_queued(&self, text: &str) -> Queued {
        let order = |words: &str| match words {
            "hold" => Order::Hold,
            "go home" => Order::Home,
            w => {
                let name = w.strip_prefix("take the ").and_then(|w| w.strip_suffix(" tower")).unwrap();
                Order::Take(self.game.tower(name))
            }
        };
        if let Some(o) = text.strip_suffix(" when done") {
            return Queued::done(order(o));
        }
        if let Some((o, n)) = text.split_once(" after ") {
            return Queued::silent(n.trim_end_matches(" s").parse().unwrap(), order(o));
        }
        let (o, n) = text.split_once(" at ").unwrap();
        Queued::battery(n.trim_end_matches(" s of battery").parse().unwrap(), order(o))
    }

    /// Blue's belief, brought up to date with the map now.
    fn believed(&self) -> Belief {
        let mut b = self.belief.clone();
        b.update(&self.game.view(Team::Blue));
        b
    }

    /// An advisor of Blue proposes that the first Blue drone takes the Red home tower, for `gain`
    /// points: from the map of `ago` seconds before, and good for `good_for` seconds after it.
    fn propose(&mut self, gain: f32, good_for: f32, ago: f32) {
        let red_home = Order::Take(self.game.tower("Red home"));
        let made = self.game.time - ago;
        let p =
            Proposal { drone: 0, order: red_home, queue: vec![], gain, made, until: made + good_for, why: "".into() };
        self.blue.advise([p]);
    }

    /// The computer commander of Blue decides on the map now.
    fn blue_decides(&mut self) {
        let view = self.game.view(Team::Blue);
        self.blue.decide(&view);
    }

    /// The advisor looks at the Blue map.
    fn look(&mut self) {
        let view = self.game.view(Team::Blue);
        self.advice = self.advisor.look(&view);
    }

    /// What the advisor said at its last look, in the spec's words.
    fn advice_said(&self) -> &'static str {
        match self.advice.first().map(|a| a.kind) {
            None => "none",
            Some(AdviceKind::TowerInDanger) => "a tower is in danger",
            Some(AdviceKind::TowerLost) => "a tower is lost",
            Some(AdviceKind::DroneDown) => "a drone is down",
            Some(AdviceKind::Behind) => "the team is behind",
        }
    }

    /// Does the game have a tower of this name? The Background sets up the towers of the valley of
    /// Towers, which a game in the Alpine Valley does not have: there, those Givens do nothing.
    fn has(&self, name: &str) -> bool {
        self.game.towers.iter().any(|t| t.name == name)
    }

    fn tower(&self, name: &str) -> &recreation_towers::Tower {
        &self.game.towers[self.game.tower(name)]
    }

    fn tower_mut(&mut self, name: &str) -> &mut recreation_towers::Tower {
        let i = self.game.tower(name);
        &mut self.game.towers[i]
    }

    /// Puts drone `i` at `at`, flying at `alt` or on the ground. In a game the teams look all the
    /// time, so they see it there at once.
    fn put(&mut self, i: usize, at: Vec2, alt: Option<f32>) {
        let d = &mut self.game.drones[i];
        d.at = at;
        d.alt = alt.unwrap_or(0.0);
        d.phase = if alt.is_some() { Phase::Flying } else { Phase::Ground };
        self.game.look();
    }

    /// Back to its base, on the ground.
    fn home(&mut self, i: usize) {
        let fresh = Game::new(self.game.rules);
        self.game.drones[i] = fresh.drones[i];
    }

    /// The order a team's drones go to a circle in: Red keeps its scout for last.
    fn order(team: Team) -> [usize; 3] {
        match team {
            Team::Blue => [0, 1, 2],
            Team::Red => [1, 2, 0],
        }
    }

    /// `n` of `team`'s drones in the circle of `tower` (on the circle's edge, 40 m out, spread
    /// round it), flying or on the ground; the team's drones that were there and are not wanted
    /// go back to the base.
    /// Puts `n` of `team`'s drones in the circle of `tower`: flying low (`Some(true)`), flying
    /// above the trees (`Some(false)`), or on the ground (`None`); and sends home the others that
    /// were there so.
    fn in_circle(&mut self, team: Team, tower: &str, n: usize, low: Option<bool>) {
        self.in_circle_by(World::order(team), team, tower, n, low)
    }

    /// The same, with the drones going in this order.
    fn in_circle_by(&mut self, order: [usize; 3], team: Team, tower: &str, n: usize, low: Option<bool>) {
        if !self.has(tower) {
            return;
        }
        let centre = self.tower(tower).at;
        let ks: Vec<usize> = match low {
            Some(true) => order.to_vec(),
            Some(false) => order.iter().skip(1).chain(order.iter().take(1)).copied().collect(),
            None => order.iter().rev().copied().collect(),
        };
        for (j, k) in ks.into_iter().enumerate() {
            let i = self.game.drone(team, k);
            let d = self.game.drones[i];
            let here = (d.at - centre).length() <= 60.0 && self.kind_of(&d) == low;
            if j < n {
                let a = j as f32 * 2.1 + if low == Some(false) { 1.0 } else { 0.0 };
                let alt = low.map(|l| if l { LOW } else { ALT });
                self.put(i, centre + 40.0 * Vec2::new(a.cos(), a.sin()), alt);
            } else if here {
                self.home(i);
            }
        }
    }

    /// How a drone is: flying low, flying above the trees, or on the ground.
    fn kind_of(&self, d: &recreation_towers::Drone) -> Option<bool> {
        (d.phase == Phase::Flying).then_some(d.alt < self.game.rules.treetop)
    }

    fn count(&self, team: Team, tower: &str, low: Option<bool>) -> f64 {
        let centre = self.tower(tower).at;
        self.game
            .drones
            .iter()
            .filter(|d| d.team == team && (d.at - centre).length() <= 60.0 && self.kind_of(d) == low)
            .filter(|d| low.is_some() || d.phase == Phase::Ground)
            .count() as f64
    }

    fn hold(&mut self, tower: &str, v: &Value) {
        if !self.has(tower) {
            return;
        }
        let holder = holder_of(v);
        let t = self.tower_mut(tower);
        t.holder = holder;
        t.control = holder.map_or(0.0, Team::sign);
        // In a game the teams look all the time: the radio shadows move with the towers.
        self.game.look();
    }

    /// Blue holds `n` towers: its home tower, then the west, the east, the centre and Red's home
    /// (the flank towers and the spire last: the section's start sets them on their own).
    fn blue_holds(&mut self, n: usize) {
        for (k, name) in ["Blue home", "west", "east", "centre", "Red home"].into_iter().enumerate() {
            let holder = if k < n {
                Some(Team::Blue)
            } else if name == "Red home" {
                Some(Team::Red)
            } else {
                None
            };
            let t = self.tower_mut(name);
            t.holder = holder;
            t.control = holder.map_or(0.0, Team::sign);
        }
    }

    /// The pilot of the second Blue drone flies toward `tower` at 20 m/s for `secs`, from a point
    /// 200 m in front of the Blue base at 50 m (outside the circle of the Blue home tower), and the commander decides once each second. With
    /// `scout`, the Red scout comes near the Blue home tower at the end.
    fn fly_toward(&mut self, tower: &str, secs: usize, scout: bool) {
        const SPEED: f32 = 20.0;
        let i = self.game.drone(Team::Blue, 1);
        let base = self.game.rules.base(Team::Blue);
        let target = self.tower(tower).at;
        let start = base + (Vec2::ZERO - base).normalize() * 200.0;
        let course = (target - start).normalize();
        for s in 0..=secs {
            if scout && s == secs {
                self.place_scout(&Value::from("near the Blue home tower"));
            }
            self.put(i, start + course * SPEED * s as f32, Some(ALT));
            self.game.drones[i].vel = course * SPEED;
            let view = self.game.view(Team::Blue);
            self.blue.decide(&view);
            if s < secs {
                self.game.step(1.0);
            }
        }
    }

    /// Blue drones with the order to take `tower`.
    fn sent_to(&self, tower: &str) -> f64 {
        let t = self.game.tower(tower);
        (0..self.game.rules.drones).filter(|&k| self.blue.order(k) == Some(Order::Take(t))).count() as f64
    }

    fn scout(&self) -> usize {
        self.game.drone(Team::Red, SCOUT)
    }

    /// A point 210 m along the middle of the mid lane from the Blue home tower.
    fn mid_lane(&self) -> Vec2 {
        self.lane(LaneName::Mid).at(210.0)
    }

    fn lane(&self, name: LaneName) -> &recreation_towers::map::Lane {
        self.game.map.lanes.iter().find(|l| l.name == name).unwrap()
    }

    /// A point on the east lane, as far out from the Blue home tower as `mid_lane` is on the mid
    /// lane (210 m, past the sight of the home tower): about 143 m from it, with the forest between.
    fn east_lane(&self) -> Vec2 {
        self.lane(LaneName::East).at(210.0)
    }

    /// Where the middle of the west lane is nearest the lake.
    fn shore(&self) -> Vec2 {
        let (lane, lake) = (self.lane(LaneName::West), self.game.map.lakes[0].at);
        (0..lane.length() as usize)
            .map(|m| lane.at(m as f32))
            .min_by(|a, b| a.distance(lake).total_cmp(&b.distance(lake)))
            .unwrap()
    }

    /// Arranged, the weather has been so all along: Blue forgets the scout it saw a moment ago,
    /// and looks again.
    fn weather_all_along(&mut self) {
        let i = self.scout();
        self.game.maps[Team::Blue.index()].drones[i] = None;
        self.game.look();
    }

    /// The nearest point of the forest to `p` (not a lane, a clearing or the lake).
    fn forest_near(&self, p: Vec2) -> Vec2 {
        let m = &self.game.map;
        (0..40)
            .flat_map(|r| (0..16).map(move |a| (r as f32 * 5.0, a as f32 * std::f32::consts::TAU / 16.0)))
            .map(|(r, a)| p + r * Vec2::new(a.cos(), a.sin()))
            .find(|&q| !m.open(q))
            .expect("forest within 200 m")
    }

    /// A point 100 m from the Red home tower, towards the middle of the field.
    fn shadow(&self) -> Vec2 {
        self.game.map.towers[4] - Vec2::new(100.0, 0.0)
    }

    /// A new game in `place`, if the game is not there. The drones that other Givens put somewhere
    /// go to the same place in the new game: the steps can come in any order.
    fn play_in(&mut self, place: Place) {
        if place == self.game.rules.place {
            return;
        }
        let season = self.game.rules.season;
        self.play(if place == Place::Alpine {
            Rules { season, ..Rules::alpine() }
        } else {
            Rules { season, ..Rules::default() }
        });
    }

    /// A new game with `rules`. The drones that other Givens put somewhere go to the same place in
    /// the new game.
    fn play(&mut self, rules: Rules) {
        self.game = Game::new(rules);
        self.blue = Commander::new(rules);
        self.advisor = Advisor::new(rules);
        self.belief = Belief::new(rules, Team::Blue);
        if let Some((name, _)) = self.blue_place {
            self.place_blue(&Value::from(name));
        }
        if let Some((name, _)) = self.scout_place {
            self.place_scout(&Value::from(name));
        }
        self.game.look();
        if let Some(words) = self.spire_holder.clone() {
            self.hold_spire(&words);
        }
        if let Some(words) = self.spire_map.clone() {
            self.mark_spire(&words);
        }
    }

    /// A new game in the Alpine Valley in `season`, from the next seed. Every drone is at its
    /// base, and each team knows what a team knows at the start.
    fn draw_new(&mut self, season: Season) {
        self.play_in(Place::Alpine);
        self.last = Some((self.game.map.bases, self.game.towers.iter().map(|t| t.at).collect()));
        (self.blue_place, self.scout_place, self.spire_map, self.spire_holder) = (None, None, None, None);
        let rules = self.game.rules;
        self.play(Rules { draw: rules.draw.wrapping_add(1), season, ..rules });
    }

    /// How far a base is from each tower other than the home towers: Blue's, Red's, its kind.
    fn tower_distances(&self) -> Vec<(f32, f32, recreation_towers::Kind)> {
        let [b, r] = self.game.map.bases;
        self.game
            .towers
            .iter()
            .filter(|t| !t.name.ends_with("home"))
            .map(|t| (t.at.distance(b), t.at.distance(r), t.kind))
            .collect()
    }

    /// The spire: its number in the game.
    fn spire(&self) -> usize {
        self.game.towers.iter().position(|t| t.kind == recreation_towers::Kind::Spire).expect("a spire")
    }

    /// Who holds the spire, as the spec words it.
    fn hold_spire(&mut self, words: &str) {
        self.spire_holder = Some(words.to_string());
        let t = self.spire();
        let holder = match words {
            "held by Blue" => Some(Team::Blue),
            "held by Red" => Some(Team::Red),
            _ => None,
        };
        self.game.towers[t].holder = holder;
        self.game.towers[t].control = holder.map_or(0.0, |h| h.sign());
    }

    /// What the Blue map has of the spire, as the spec words it: unknown, or found and held as
    /// it says, as the team saw it a moment ago.
    fn mark_spire(&mut self, words: &str) {
        self.spire_map = Some(words.to_string());
        let t = self.spire();
        let s = &mut self.game.maps[0].towers[t];
        s.found = words != "unknown";
        s.seen = false;
        s.time = self.game.time;
        s.holder = match words {
            "held by Blue" => Some(Team::Blue),
            "held by Red" => Some(Team::Red),
            _ => None,
        };
        s.control = s.holder.map_or(0.0, |h| h.sign());
    }

    /// A point of open ground `d` m from the spire, from where a drone flying low sees it across
    /// open ground (`seen`), or with woods between.
    fn near_spire(&self, d: f32, seen: bool) -> Vec2 {
        let (g, at) = (self.ground(), self.game.towers[self.spire()].at);
        (0..360)
            .map(|k| at + d * Vec2::from_angle((k as f32).to_radians()))
            .find(|&p| g.open_distance(p) <= if seen { -20.0 } else { 0.0 } && g.line_open(p, at) == seen)
            .expect("such a point round the spire")
    }

    /// Whether the place of the Alpine Valley with this name is open ground or wooded.
    fn cover_at(&self, place: &str) -> &'static str {
        // The valley of Towers has no such place: none of it is open.
        let Some(g) = self.game.map.ground.as_deref() else { return "wooded" };
        if g.place(place).is_some_and(|p| g.open(p)) { "open" } else { "wooded" }
    }

    /// The airfield of the Alpine Valley: where the steps there put the first Blue drone.
    fn airfield(&self) -> Vec2 {
        self.ground().place("the airfield").expect("the Alpine Valley has an airfield")
    }

    fn ground(&self) -> &recreation_towers::ground::Ground {
        self.game.map.ground.as_deref().expect("a game in the Alpine Valley")
    }

    /// A point of open ground `d` m from the airfield (where the steps put the first Blue drone)
    /// that it sees along open ground (`seen`, 20 m or more into the open), or does not.
    fn off_the_airfield(&self, d: f32, seen: bool) -> Vec2 {
        let (g, a) = (self.ground(), self.airfield());
        // Blue's base and home tower look too: a point hidden from the drone is hidden from them,
        // with woods between, or past what they see.
        let m = &self.game.map;
        let r = self.game.rules;
        let others = [(m.bases[0], r.base_vision), (m.towers[0], r.vision(recreation_towers::Kind::Fort))];
        (0..360)
            .map(|k| a + d * Vec2::from_angle((k as f32).to_radians()))
            .find(|&p| {
                g.open_distance(p) <= if seen { -20.0 } else { 0.0 }
                    && g.line_open(a, p) == seen
                    && (seen
                        || others.iter().all(|&(e, range)| {
                            e.distance(p) > range || (e.distance(p) > r.look_down && !g.line_open(e, p))
                        }))
            })
            .expect("such a point round the airfield")
    }

    /// A meadow about `d` m from the first Blue drone, with woods between them.
    /// A meadow `d` m from the first Blue drone, with woods between them, that the open ground
    /// leads to by a low way (`led`), or does not.
    fn meadow_behind_woods(&self, d: f32, led: bool) -> Vec2 {
        let g = self.ground();
        let from = self.game.drones[self.game.drone(Team::Blue, 0)].at;
        (0..360)
            .map(|k| from + d * Vec2::from_angle((k as f32).to_radians()))
            .find(|&p| g.open_distance(p) <= -30.0 && !g.line_open(from, p) && g.path(from, p).is_some() == led)
            .expect("a meadow behind the woods")
    }

    fn place_blue(&mut self, v: &Value) {
        let i = self.game.drone(Team::Blue, 0);
        let m = &self.game.map;
        let (name, at, alt) = match v.as_str().unwrap_or_default() {
            "at the Blue home tower" => ("at the Blue home tower", m.towers[0], Some(15.0)),
            "low in the mid lane" => ("low in the mid lane", self.mid_lane(), Some(LOW)),
            "low in the west lane, on the shore of the lake" => {
                ("low in the west lane, on the shore of the lake", self.shore(), Some(LOW))
            }
            "near the Red home tower" => ("near the Red home tower", self.shadow(), Some(ALT)),
            "over its base" => ("over its base", m.bases[0], Some(ALT)),
            "in the west circle" => ("in the west circle", m.towers[1] + Vec2::new(40.0, 0.0), Some(LOW)),
            "low on the airfield" => {
                self.play_in(Place::Alpine);
                ("low on the airfield", self.airfield(), Some(LOW))
            }
            "low in the open, 120 m from the spire" => {
                self.play_in(Place::Alpine);
                ("low in the open, 120 m from the spire", self.near_spire(120.0, true), Some(LOW))
            }
            "low behind the woods, 120 m from the spire" => {
                self.play_in(Place::Alpine);
                ("low behind the woods, 120 m from the spire", self.near_spire(120.0, false), Some(LOW))
            }
            "high over the spire" => {
                self.play_in(Place::Alpine);
                ("high over the spire", self.game.towers[self.spire()].at, Some(ALT))
            }
            "high over the Red base" => {
                self.play_in(Place::Alpine);
                ("high over the Red base", self.game.map.bases[1], Some(ALT))
            }
            other => match away_from(m, other) {
                Some((name, at)) => (name, at, Some(ALT)),
                None => {
                    // On the ground where it starts the game.
                    self.home(i);
                    self.game.look();
                    self.blue_place = Some(("at its base", self.game.drones[i].at));
                    return;
                }
            },
        };
        self.put(i, at, alt);
        self.blue_place = Some((name, at));
    }

    /// The second Blue drone, flying that far east of the Red home tower, or at its base.
    fn place_second(&mut self, v: &Value) {
        let i = self.game.drone(Team::Blue, 1);
        let words = v.as_str().unwrap_or_default();
        if words == "high over the west tower" {
            let at = self.game.map.towers[1] + Vec2::new(0.0, 40.0);
            self.put(i, at, Some(ALT));
            return;
        }
        match away_from(&self.game.map, words) {
            Some((_, at)) => self.put(i, at, Some(ALT)),
            None => self.home(i),
        }
    }

    fn place_scout(&mut self, v: &Value) {
        let i = self.scout();
        let blue = self.game.drone(Team::Blue, 0);
        let new = |name: &'static str| Some((name, Vec2::ZERO));
        let (name, at, alt) = match v.as_str().unwrap_or_default() {
            "low in the east lane, near the first Blue drone" => {
                (new("low in the east lane, near the first Blue drone"), self.east_lane(), Some(LOW))
            }
            "high over the east lane, near the first Blue drone" => {
                (new("high over the east lane, near the first Blue drone"), self.east_lane(), Some(ALT))
            }
            "low in the mid lane, ahead of the first Blue drone" => (
                new("low in the mid lane, ahead of the first Blue drone"),
                self.lane(LaneName::Mid).at(330.0),
                Some(LOW),
            ),
            "low over the lake" => (new("low over the lake"), self.game.map.lakes[0].at, Some(LOW)),
            "low behind the woods, 140 m from the first Blue drone" => {
                self.play_in(Place::Alpine);
                (
                    new("low behind the woods, 140 m from the first Blue drone"),
                    self.off_the_airfield(140.0, false),
                    Some(LOW),
                )
            }
            "low across the meadow, 140 m from the first Blue drone" => {
                self.play_in(Place::Alpine);
                (
                    new("low across the meadow, 140 m from the first Blue drone"),
                    self.off_the_airfield(140.0, true),
                    Some(LOW),
                )
            }
            "5 m from the first Blue drone" => {
                let b = self.game.drones[blue];
                (new("5 m from the first Blue drone"), b.at + Vec2::new(5.0, 0.0), Some(b.alt))
            }
            // The two drones over the nearest forest: the scout low under the trees, the Blue drone
            // just above them.
            "low under the trees, 7 m below the first Blue drone" => {
                let at = self.forest_near(self.game.drones[blue].at);
                self.put(blue, at, Some(LOW + 7.0));
                (new("low under the trees, 7 m below the first Blue drone"), at, Some(LOW))
            }
            // 268 m from the Blue home tower and from the centre tower: past what either sees, within
            // what both find.
            "high between the Blue home tower and the centre tower" => (
                new("high between the Blue home tower and the centre tower"),
                (self.game.map.towers[0] + self.game.map.towers[2]) / 2.0 + Vec2::new(0.0, 160.0),
                Some(ALT),
            ),
            "50 m from the first Blue drone" => {
                (new("50 m from the first Blue drone"), self.shadow() + Vec2::new(0.0, 50.0), Some(ALT))
            }
            _ => (None, Vec2::ZERO, None),
        };
        if let Some((name, _)) = name {
            self.put(i, at, alt);
            self.scout_place = Some((name, at));
            return;
        }
        self.scout_place = None;
        match v.as_str().unwrap_or_default() {
            "near a Blue drone" => {
                self.put(blue, Vec2::ZERO, Some(ALT));
                self.put(i, Vec2::new(100.0, 0.0), Some(ALT));
            }
            "far from anything Blue" => {
                let east = self.tower("east").at;
                self.put(i, east + Vec2::new(100.0, 0.0), Some(ALT));
            }
            "near the Blue home tower" => {
                let home = self.tower("Blue home").at;
                self.put(i, home + Vec2::new(100.0, 0.0), Some(ALT));
            }
            _ => self.home(i),
        }
    }

    /// What the Blue drone's last plan is, in the spec's words.
    fn way(&self) -> &'static str {
        // In the Alpine Valley: a way of legs that are all open ground, that turns where the straight
        // line would cross the woods.
        if let (Some(g), Some(p)) = (&self.game.map.ground, &self.plan)
            && p.path.len() >= 3
            && p.path.windows(2).all(|w| g.line_open(w[0], w[1]))
            && !g.line_open(p.path[0], *p.path.last().unwrap())
        {
            return "over open ground, round the woods";
        }
        match self.plan.as_ref().map(|p| (p.path.is_empty(), p.lane)) {
            Some((false, Some(LaneName::West))) => "along the west lane",
            Some((false, Some(LaneName::Mid))) => "along the mid lane",
            Some((false, Some(LaneName::East))) => "along the east lane",
            _ => "straight over the forest",
        }
    }

    /// The first Blue drone is sent to `target`, `low` or high.
    /// Sends the first Blue drone to take the tower at `tower`.
    fn take_blue(&mut self, tower: Vec2, low: bool) {
        let d = self.game.drones[self.game.drone(Team::Blue, 0)];
        self.plan = Some(flight::take(&self.game.map, d.at, tower, low));
    }

    fn send_blue(&mut self, target: Vec2, low: bool) {
        let d = self.game.drones[self.game.drone(Team::Blue, 0)];
        self.plan = Some(flight::plan(&self.game.map, d.at, target, low));
    }

    /// The filter of the link, told what the referee's game has: who holds the towers, where the drones are.
    /// It says whether the first Blue drone's frames go through.
    fn filter_passes_blue(&self) -> &'static str {
        let mut filter = LinkFilter::new(self.game.rules);
        filter.set_holders(&self.game.towers.iter().map(|t| t.holder).collect::<Vec<_>>());
        for (i, d) in self.game.drones.iter().enumerate() {
            filter.set_drone(i, d.at, d.alt, d.phase == Phase::Flying);
        }
        if filter.reaches(self.game.drone(Team::Blue, 0)) { "yes" } else { "no" }
    }

    fn blue_link(&self) -> &'static str {
        match self.game.link(self.game.drone(Team::Blue, 0)) {
            Link::Up => "in contact",
            Link::Cut => "cut",
            Link::Lost => "lost",
        }
    }

    /// The tallest mountain on the map at `at`, near the point, to the metre.
    fn mountains_at(&self, at: Vec2) -> f64 {
        self.game.map.mountain_height(at).round() as f64
    }

    fn sent_point_clear(&self) -> bool {
        self.plan.as_ref().is_some_and(|p| self.game.map.mountain_height(p.target) < 1.0)
    }

    fn scout_seen(&self) -> &'static str {
        match self.game.maps[Team::Blue.index()].drones[self.scout()] {
            None => "unknown",
            Some(s) if s.seen => "seen",
            Some(_) => "last seen",
        }
    }
}

/// "150 m from the Red home tower": that far east of the tower, and the words.
fn away_from(m: &recreation_towers::Map, words: &str) -> Option<(&'static str, Vec2)> {
    const PLACES: [(&str, f32, usize); 9] = [
        ("130 m from the Red home tower", 130.0, 4),
        ("210 m from the Red home tower", 210.0, 4),
        ("230 m from the Red home tower", 230.0, 4),
        ("150 m from the Red home tower", 150.0, 4),
        ("170 m from the Red home tower", 170.0, 4),
        ("190 m from the centre tower", 190.0, 2),
        ("210 m from the centre tower", 210.0, 2),
        ("110 m from the west tower", 110.0, 1),
        ("130 m from the west tower", 130.0, 1),
    ];
    PLACES.iter().find(|p| p.0 == words).map(|&(name, d, tower)| (name, m.towers[tower] + Vec2::new(0.0, d)))
}

fn holder_of(v: &Value) -> Option<Team> {
    match v.as_str() {
        Some("held by Blue") => Some(Team::Blue),
        Some("held by Red") => Some(Team::Red),
        _ => None,
    }
}

fn holder_name(h: Option<Team>) -> &'static str {
    match h {
        Some(Team::Blue) => "held by Blue",
        Some(Team::Red) => "held by Red",
        None => "neutral",
    }
}

/// To a tenth: the referee steps in floats.
fn tenth(x: f32) -> f64 {
    (x as f64 * 10.0).round() / 10.0
}

fn bindings() -> Bindings<World> {
    let count = |n: &Value| n.as_f64().unwrap_or(0.0) as usize;
    Bindings::new(World::new())
        .observe("the game of Towers", |w| match w.game.outcome {
            None => "in play",
            Some(Outcome::Won(Team::Blue)) => "won by Blue",
            Some(Outcome::Won(Team::Red)) => "won by Red",
            Some(Outcome::Draw) => "a draw",
        })
        .arrange("the game of Towers", |w, v| {
            w.game.outcome = match v.as_str() {
                Some("won by Blue") => Some(Outcome::Won(Team::Blue)),
                Some("won by Red") => Some(Outcome::Won(Team::Red)),
                Some("a draw") => Some(Outcome::Draw),
                _ => None,
            }
        })
        .observe("the time left", |w| tenth(w.game.time_left()))
        .arrange("the time left", |w, v| w.game.time = w.game.rules.duration - v.as_f64().unwrap() as f32)
        .observe("the score of Blue", |w| w.game.score[0].floor() as f64)
        .set("the score of Blue", |w, v| w.game.score[0] = v.as_f64().unwrap() as f32)
        .observe("the score of Red", |w| w.game.score[1].floor() as f64)
        .arrange("the score of Red", |w, v| w.game.score[1] = v.as_f64().unwrap() as f32)
        .observe("the towers held by Blue", |w| {
            w.game.towers.iter().filter(|t| t.holder == Some(Team::Blue)).count() as f64
        })
        .set("the towers held by Blue", move |w, v| w.blue_holds(count(v)))
        .arrange("the towers held by Blue", move |w, v| w.blue_holds(count(v)))
        // The flank towers and their circles.
        .observe("the west tower", |w| holder_name(w.tower("west").holder))
        .arrange("the west tower", |w, v| w.hold("west", v))
        .observe("the centre tower", |w| holder_name(w.tower("centre").holder))
        .arrange("the centre tower", |w, v| w.hold("centre", v))
        .observe("the control of the west tower", |w| tenth(100.0 * w.tower("west").control))
        .arrange("the control of the west tower", |w, v| {
            if !w.has("west") {
                return;
            }
            w.tower_mut("west").control = v.as_f64().unwrap() as f32 / 100.0
        })
        .observe("the circle of the west tower", |w| if w.tower("west").contested { "contested" } else { "quiet" })
        .observe("the Blue drones in the west circle", |w| w.count(Team::Blue, "west", Some(true)))
        .set("the Blue drones in the west circle", move |w, v| w.in_circle(Team::Blue, "west", count(v), Some(true)))
        .observe("the Red drones in the west circle", |w| w.count(Team::Red, "west", Some(true)))
        .set("the Red drones in the west circle", move |w, v| w.in_circle(Team::Red, "west", count(v), Some(true)))
        .observe("the Blue drones above the trees over the west circle", |w| w.count(Team::Blue, "west", Some(false)))
        .set("the Blue drones above the trees over the west circle", move |w, v| {
            w.in_circle(Team::Blue, "west", count(v), Some(false))
        })
        .observe("the Blue drones on the ground in the west circle", |w| w.count(Team::Blue, "west", None))
        .set("the Blue drones on the ground in the west circle", move |w, v| {
            w.in_circle(Team::Blue, "west", count(v), None)
        })
        .observe("the east tower", |w| holder_name(w.tower("east").holder))
        .arrange("the east tower", |w, v| w.hold("east", v))
        .observe("the control of the east tower", |w| tenth(100.0 * w.tower("east").control))
        .arrange("the control of the east tower", |w, v| {
            if !w.has("east") {
                return;
            }
            w.tower_mut("east").control = v.as_f64().unwrap() as f32 / 100.0
        })
        .observe("the Red drones in the east circle", |w| w.count(Team::Red, "east", Some(true)))
        .set("the Red drones in the east circle", move |w, v| w.in_circle(Team::Red, "east", count(v), Some(true)))
        // What Blue knows.
        .observe("the Red scout", |w| {
            let d = w.game.drones[w.scout()];
            if let Some((name, at)) = w.scout_place
                && d.phase == Phase::Flying
                && d.at == at
            {
                name
            } else if d.phase != Phase::Flying {
                "at its base"
            } else if (d.at - w.tower("east").at).length() < 150.0 {
                "far from anything Blue"
            } else if (d.at - w.tower("Blue home").at).length() < 150.0 {
                "near the Blue home tower"
            } else {
                "near a Blue drone"
            }
        })
        .arrange("the Red scout", |w, v| w.place_scout(v))
        // Routes are the commander app's: with no app, no drone has one.
        .observe("the points in the route of the first Blue drone", |_| 0.0)
        .arrange("the points in the route of the first Blue drone", |_, _| {})
        .observe("the Red scout on the Blue map", |w| w.scout_seen())
        .observe("the Red scout on the Red map", |w| {
            let k = w.scout() % w.game.rules.drones;
            if w.game.view(Team::Red).drones[k].spotted { "spotted" } else { "hidden" }
        })
        .observe("the age of the Red scout on the Blue map", |w| {
            w.game.maps[Team::Blue.index()].drones[w.scout()].map_or(0.0, |s| tenth(w.game.time - s.time))
        })
        .observe("the east tower on the Blue map", |w| {
            holder_name(w.game.maps[Team::Blue.index()].towers[w.game.tower("east")].holder)
        })
        .arrange("the east tower on the Blue map", |w, v| {
            if !w.has("east") {
                return;
            }
            let i = w.game.tower("east");
            let time = w.game.time;
            let s = &mut w.game.maps[Team::Blue.index()].towers[i];
            s.holder = holder_of(v);
            s.control = s.holder.map_or(0.0, Team::sign);
            s.time = time;
            s.seen = false;
        })
        .on("the game runs for 3 seconds", |w| w.run(3.0))
        .on("the game runs for 110 seconds", |w| w.run(110.0))
        .on("the game runs for 10 seconds", |w| w.run(10.0))
        .on("the game runs for 15 seconds", |w| w.run(15.0))
        .on("the game runs for 20 seconds", |w| w.run(20.0))
        .on("the game runs for 45 seconds", |w| w.run(45.0))
        .on("the game runs for 30 seconds", |w| w.run(30.0))
        .on("the game runs for 40 seconds", |w| w.run(40.0))
        .on("the game runs for 90 seconds", |w| w.run(90.0))
        .on("the game runs for 25 seconds", |w| w.run(25.0))
        .on("the game runs for 1 minute", |w| w.run(60.0))
        .on("the Red scout flies into the fog for 10 seconds", |w| {
            let i = w.scout();
            w.put(i, Vec2::new(250.0, 300.0), Some(ALT));
            w.run(10.0);
        })
        .on("a Blue drone flies near the east tower", |w| {
            let i = w.game.drone(Team::Blue, 0);
            let east = w.tower("east").at;
            w.put(i, east + Vec2::new(-100.0, -100.0), Some(ALT));
        })
        // Blue's computer commander.
        .observe("the order of the first Blue drone", |w| w.order_of(0))
        .arrange("the order of the first Blue drone", |w, v| {
            let tower = v.as_str().and_then(|v| v.strip_prefix("take the ")).and_then(|v| v.strip_suffix(" tower"));
            let order = tower.map(|t| Order::Take(w.game.tower(t)));
            w.blue.assign(0, order);
        })
        .observe("the order of the second Blue drone", |w| w.order_of(1))
        .arrange("the order of the second Blue drone", |w, v| {
            let tower = v.as_str().and_then(|v| v.strip_prefix("take the ")).and_then(|v| v.strip_suffix(" tower"));
            let order = tower.map(|t| Order::Take(w.game.tower(t)));
            w.blue.assign(1, order);
        })
        // A person who flies the second Blue drone (28-pilots.expect).
        .observe("the flyer of the second Blue drone", |w| if w.piloted { "a person" } else { "the computer" })
        .arrange("the flyer of the second Blue drone", |w, v| {
            w.piloted = v.as_str() == Some("a person");
            w.blue.set_piloted(if w.piloted { vec![1] } else { vec![] });
        })
        .on("the computer commander of Blue decides for the first time", |w| {
            let on = w.blue.advisors() > 0;
            w.blue = Commander::new(w.game.rules).with_lookahead(on);
            w.blue.set_piloted(if w.piloted { vec![1] } else { vec![] });
            let view = w.game.view(Team::Blue);
            w.blue.decide(&view);
        })
        .observe("the mission of the second Blue drone", |w| match w.blue.order(1) {
            Some(Order::Take(_)) => "a tower to take",
            _ => "empty",
        })
        .on("the pilot of the second Blue drone flies toward the east tower for 6 seconds", |w| {
            w.fly_toward("east", 6, false)
        })
        .on("the pilot of the second Blue drone turns toward the east tower for 3 seconds", |w| {
            w.fly_toward("east", 3, false)
        })
        .on("the pilot of the second Blue drone flies toward the west tower for 6 seconds", |w| {
            w.fly_toward("west", 6, false)
        })
        .on(
            "the pilot of the second Blue drone flies toward the east tower, and the Red scout comes near the Blue home tower",
            |w| w.fly_toward("east", 6, true),
        )
        .observe("the Blue drones sent to the east tower", |w| w.sent_to("east"))
        .observe("the Blue drones sent to the west tower", |w| w.sent_to("west"))
        .observe("the Blue drones sent to the Blue home tower", |w| w.sent_to("Blue home"))
        .observe("the order of the third Blue drone", |w| w.order_of(2))
        .observe("the order of the fourth Blue drone", |w| w.order_of(3))
        .observe("the towers with a Blue drone on the way", |w| {
            let mut on_the_way: Vec<usize> = (0..w.game.rules.drones)
                .filter_map(|k| match w.blue.order(k) {
                    Some(Order::Take(t)) => Some(t),
                    _ => None,
                })
                .collect();
            on_the_way.sort_unstable();
            on_the_way.dedup();
            on_the_way.len() as f64
        })
        .on("the computer commander of Blue decides", |w| {
            let view = w.game.view(Team::Blue);
            w.blue.decide(&view);
        })
        // The search of an unknown map (alpine/05-search.expect).
        .on("the computer commander of Blue decides at the start of a game", |w| {
            w.draw_new(w.game.rules.season);
            let on = w.blue.advisors() > 0;
            w.blue = Commander::new(w.game.rules).with_lookahead(on);
            let view = w.game.view(Team::Blue);
            w.blue.decide(&view);
        })
        .on("a Blue drone finds the spire and the computer commander of Blue decides", |w| {
            w.mark_spire("neutral");
            let view = w.game.view(Team::Blue);
            w.blue.decide(&view);
        })
        .observe("the Blue drones that search", |w| {
            (0..w.game.rules.drones).filter(|&k| w.blue.searching(k).is_some()).count() as f64
        })
        .observe("the parts of the valley that the Blue drones search", |w| {
            let mut parts: Vec<usize> = (0..w.game.rules.drones).filter_map(|k| w.blue.searching(k)).collect();
            parts.sort_unstable();
            parts.dedup();
            parts.len() as f64
        })
        // The drones stay where they are: what the commander decides, not where the drones go.
        .on("the computer commander of Blue plays for 15 seconds", |w| {
            for _ in 0..15 {
                let view = w.game.view(Team::Blue);
                w.blue.decide(&view);
                w.run(1.0);
            }
            let view = w.game.view(Team::Blue);
            w.blue.decide(&view);
        })
        // The advisors of the computer commander: proposals that it takes or not.
        .observe("the proposal in the hand of the Blue commander", |w| w.proposed.clone())
        .arrange("the proposal in the hand of the Blue commander", |w, v| {
            w.proposed = v.as_str().unwrap_or("none").to_string();
            match v.as_str() {
                Some("the Red home tower for 48 points") => w.propose(48.0, 60.0, 0.0),
                Some("the Red home tower for 30 points") => w.propose(30.0, 60.0, 0.0),
                Some("the Red home tower for 48 points, good for 5 seconds") => w.propose(48.0, 5.0, 0.0),
                Some("the Red home tower for 48 points, from the map of 3 seconds before") => {
                    w.propose(48.0, 60.0, 3.0)
                }
                _ => {}
            }
        })
        .on("the computer commander of Blue weighs the proposal", |w| w.blue_decides())
        .on("the computer commander of Blue weighs the proposal 10 seconds later", |w| {
            w.run(10.0);
            w.blue_decides();
        })
        .observe("the advisor of the computer commander of Blue", |w| {
            if w.blue.advisors() == 0 { "none" } else { "the lookahead" }
        })
        .arrange("the advisor of the computer commander of Blue", |w, v| {
            let on = v.as_str() != Some("none");
            let blue = std::mem::replace(&mut w.blue, Commander::new(w.game.rules));
            w.blue = blue.with_lookahead(on);
        })
        // Blue's advisor.
        .observe("the advice of Blue", |w| w.advice_said())
        .on("the advisor of Blue looks", |w| w.look())
        .on("the advisor of Blue looks twice", |w| {
            w.look();
            w.run(1.0);
            w.look();
        })
        .on("the advisor of Blue looks, and again 31 seconds later", |w| {
            w.look();
            w.run(31.0);
            w.look();
        })
        .on("the advisor of Blue looks after 10 seconds of play", |w| {
            w.run(10.0);
            w.look();
        })
        .on("Red takes the west tower while the advisor of Blue watches", |w| {
            w.look();
            w.hold("west", &Value::from("held by Red"));
            w.look();
        })
        // The lanes: where the first Blue drone is, and the way it is sent.
        .observe("the first Blue drone", |w| {
            let d = w.game.drones[w.game.drone(Team::Blue, 0)];
            match w.blue_place {
                Some((name, at)) if d.phase == Phase::Flying && d.at == at => name,
                _ => "at its base",
            }
        })
        .arrange("the first Blue drone", |w, v| w.place_blue(v))
        .on("the first Blue drone is sent high to the west tower", |w| {
            let west = w.tower("west").at;
            w.take_blue(west, false)
        })
        .on("the first Blue drone is sent low to the west tower", |w| {
            let west = w.tower("west").at;
            w.take_blue(west, true)
        })
        .on("the Blue team watches its map for 10 seconds", |w| w.run(10.0))
        .on("a new game is drawn", |w| w.draw_new(w.game.rules.season))
        .on("a new game in winter is drawn", |w| w.draw_new(Season::Winter))
        .on("the first Blue drone is sent low to a meadow 600 m away, behind the woods", |w| {
            w.play_in(Place::Alpine);
            let to = w.meadow_behind_woods(600.0, true);
            w.send_blue(to, true)
        })
        .on("the first Blue drone is sent low to a meadow that the open ground reaches only far round", |w| {
            w.play_in(Place::Alpine);
            let to = w.meadow_behind_woods(600.0, false);
            w.send_blue(to, true)
        })
        .on("the first Blue drone is sent low to a point in the forest", |w| {
            w.send_blue(Vec2::new(-100.0, 100.0), true)
        })
        .observe("the way of the first Blue drone", |w| w.way())
        .observe("the gap between the way of the first Blue drone and the trees", |w| {
            let g = w.ground();
            let path = &w.plan.as_ref().expect("a way").path;
            let gap = path
                .windows(2)
                .flat_map(|s| {
                    let n = (s[0].distance(s[1]).ceil() as usize).max(1);
                    (0..=n).map(move |k| s[0].lerp(s[1], k as f32 / n as f32))
                })
                .map(|p| g.tree_gap(p))
                .fold(f32::MAX, f32::min);
            gap as f64
        })
        .observe("the orbit of the first Blue drone", |w| {
            if w.plan.as_ref().is_some_and(|p| p.circle_low) { "low" } else { "high" }
        })
        // The radio shadows.
        .observe("the Red home tower", |w| holder_name(w.tower("Red home").holder))
        .arrange("the Red home tower", |w, v| w.hold("Red home", v))
        .observe("the second Blue drone", |w| {
            let d = w.game.drones[w.game.drone(Team::Blue, 1)];
            if d.phase != Phase::Flying {
                return "at its base".to_string();
            }
            let m = &w.game.map;
            if d.at.distance(m.towers[1] + Vec2::new(0.0, 40.0)) < 1.0 && d.alt >= w.game.rules.treetop {
                return "high over the west tower".to_string();
            }
            let d_red = (d.at - m.towers[4]).length().round();
            format!("{d_red} m from the Red home tower")
        })
        .arrange("the second Blue drone", |w, v| w.place_second(v))
        .observe("the link of the first Blue drone", |w| w.blue_link())
        .observe("the link filter lets the frames of the first Blue drone through", |w| w.filter_passes_blue())
        .arrange("the link filter lets the frames of the first Blue drone through", |_, _| {})
        .on("the first Blue drone flies out of the radio shadow", |w| {
            w.place_blue(&Value::from("at the Blue home tower"))
        })
        .on("the first Blue drone flies into the radio shadow for 10 seconds", |w| {
            w.place_blue(&Value::from("near the Red home tower"));
            w.run(10.0);
        })
        .on("the first Blue drone flies through the radio shadow for 10 seconds", |w| {
            w.place_blue(&Value::from("near the Red home tower"));
            w.run(10.0);
            w.place_blue(&Value::from("at the Blue home tower"));
        })
        .observe("the first Blue drone on the Blue map", |w| {
            match w.game.maps[Team::Blue.index()].drones[w.game.drone(Team::Blue, 0)] {
                Some(s) if s.seen => "live",
                _ => "last in contact",
            }
        })
        .observe("the age of the first Blue drone on the Blue map", |w| {
            let i = w.game.drone(Team::Blue, 0);
            w.game.maps[Team::Blue.index()].drones[i].map_or(0.0, |s| tenth(w.game.time - s.time))
        })
        // The battery.
        .observe("the enemy drones on board the first Blue drone", |w| {
            w.game.edge_obs(w.game.drone(Team::Blue, 0)).enemies.len() as f64
        })
        .observe("the west tower on board the first Blue drone", |w| {
            let west = w.game.tower("west");
            let obs = w.game.edge_obs(w.game.drone(Team::Blue, 0));
            obs.towers.iter().find(|t| t.index == west).map_or("unseen", |t| holder_name(t.holder))
        })
        .observe("the time out of contact on board the first Blue drone", |w| {
            tenth(w.game.edge_obs(w.game.drone(Team::Blue, 0)).silent)
        })
        .observe("the layout", |w| match w.game.rules.layout {
            recreation_towers::map::LayoutKind::Valley => "the valley",
            recreation_towers::map::LayoutKind::Chain => "the chain",
        })
        .arrange("the layout", |w, v| {
            let layout = if v.as_str() == Some("the chain") {
                recreation_towers::map::LayoutKind::Chain
            } else {
                recreation_towers::map::LayoutKind::Valley
            };
            // A new game only for a new layout: what other Givens arranged stays.
            if layout != w.game.rules.layout {
                w.game = Game::new(Rules { layout, ..w.game.rules });
                w.game.look();
            }
        })
        .observe("the place", |w| match w.game.rules.place {
            Place::Valley => "the valley of Towers",
            Place::Alpine => "the Alpine Valley",
        })
        .arrange("the place", |w, v| {
            w.play_in(if v.as_str() == Some("the Alpine Valley") { Place::Alpine } else { Place::Valley })
        })
        .observe("the ground on the airfield", |w| w.cover_at("the airfield"))
        .observe("the ground on the lake", |w| w.cover_at("the lake"))
        .observe("the ground on the railway", |w| w.cover_at("the railway"))
        .observe("the ground on a ski run", |w| w.cover_at("a ski run"))
        .observe("the ground in the woods north-east of the airfield", |w| {
            w.cover_at("the woods north-east of the airfield")
        })
        .observe("the towers in the game", |w| w.game.towers.len() as f64)
        .observe("the distance between the bases", |w| {
            let [b, r] = w.game.map.bases;
            if b.distance(r) >= 1200.0 { "at least 1.2 km" } else { "under 1.2 km" }
        })
        .observe("every tower and base", |w| {
            let g = w.ground();
            let towers = w.game.towers.iter().map(|t| t.at);
            if towers.chain(w.game.map.bases).all(|p| g.open(p)) {
                "on open ground"
            } else {
                "not all on open ground"
            }
        })
        .observe("the twin towers", |w| {
            // Each tower but the spire has a twin of its kind: Blue's base is as far from it as
            // Red's base is from the twin, and the other way round.
            let near = |a: f32, b: f32| (a - b).abs() <= 0.05 * a.max(b);
            let towers = w.tower_distances();
            let twinned = |&(b, r, kind): &(f32, f32, recreation_towers::Kind)| {
                towers.iter().any(|&(b2, r2, k2)| k2 == kind && (b2, r2) != (b, r) && near(b, r2) && near(r, b2))
            };
            let all = towers.iter().filter(|t| t.2 != recreation_towers::Kind::Spire).all(twinned);
            if all && towers.len() > 1 { "as far from the bases, to within 5 %" } else { "not as far from the bases" }
        })
        .observe("the ground for towers on each side of the line halfway between the bases", |w| {
            let [b, r] = w.game.map.bases;
            let ground = w.game.map.ground.clone().expect("a place with ground");
            let side = |own: Vec2, other: Vec2| {
                let near = |p: &&Vec2| p.distance(own) < p.distance(other) && p.distance(own) >= 300.0;
                ground.room_for_towers().iter().filter(near).count() as f32
            };
            let (nb, nr) = (side(b, r), side(r, b));
            if (nb - nr).abs() <= 0.05 * nb.max(nr) { "even, to within 5 %" } else { "uneven" }
        })
        .observe("the spire's distances to the two bases", |w| {
            let spire = w.tower_distances().into_iter().find(|t| t.2 == recreation_towers::Kind::Spire);
            match spire {
                Some((b, r, _)) if (b - r).abs() <= 0.05 * b.max(r) => "even, to within 5 %",
                _ => "uneven",
            }
        })
        .observe("the new game", |w| {
            let (bases, towers) = w.last.clone().expect("a game before this one");
            let near = |a: &[Vec2], b: &[Vec2]| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.distance(*q) <= 50.0);
            let now: Vec<Vec2> = w.game.towers.iter().map(|t| t.at).collect();
            if near(&bases, &w.game.map.bases) && near(&towers, &now) {
                "in the same places as the last"
            } else {
                "in other places"
            }
        })
        .observe("the score that wins", |w| w.game.rules.win_score as f64)
        .observe("the season", |w| match w.game.rules.season {
            Season::Summer => "summer",
            Season::Winter => "winter",
        })
        .arrange("the season", |w, v| {
            let season = if v.as_str() == Some("winter") { Season::Winter } else { Season::Summer };
            if season != w.game.rules.season {
                w.play(Rules { season, ..w.game.rules });
            }
        })
        .observe("the towers on the Blue map", |w| w.game.maps[0].towers.iter().filter(|s| s.found).count() as f64)
        .observe("the Red base on the Blue map", |w| if w.game.maps[0].bases_found[1] { "found" } else { "unknown" })
        .observe("the spire on the Blue map", |w| {
            let s = w.game.maps[0].towers[w.spire()];
            if s.found { holder_name(s.holder) } else { "unknown" }
        })
        .arrange("the spire on the Blue map", |w, v| w.mark_spire(v.as_str().unwrap_or_default()))
        .observe("the spire", |w| holder_name(w.game.towers[w.spire()].holder))
        .arrange("the spire", |w, v| w.hold_spire(v.as_str().unwrap_or_default()))
        .observe("the game drawn again in summer from its seed", |w| {
            let again = Game::new(Rules { season: Season::Summer, ..w.game.rules });
            let at = |g: &Game| (g.map.bases, g.towers.iter().map(|t| (t.name.clone(), t.at)).collect::<Vec<_>>());
            if at(&again) == at(&w.game) { "the same" } else { "different" }
        })
        .observe("the game drawn again from its seed", |w| {
            let again = Game::new(w.game.rules);
            let at = |g: &Game| (g.map.bases, g.towers.iter().map(|t| (t.name.clone(), t.at)).collect::<Vec<_>>());
            if at(&again) == at(&w.game) { "the same" } else { "different" }
        })
        .observe("the Blue west outpost", |w| holder_name(w.tower("Blue west outpost").holder))
        .observe("the Blue drones in the Blue west outpost circle", |w| {
            w.count(Team::Blue, "Blue west outpost", Some(true))
        })
        // The outpost's drones leave the first Blue drone for last: no step about an outpost puts
        // it there, and a Given may put it somewhere else.
        .set("the Blue drones in the Blue west outpost circle", move |w, v| {
            w.in_circle_by([1, 2, 0], Team::Blue, "Blue west outpost", count(v), Some(true))
        })
        .arrange("the Blue drones in the Blue west outpost circle", move |w, v| {
            w.in_circle_by([1, 2, 0], Team::Blue, "Blue west outpost", count(v), Some(true))
        })
        .observe("the spread of the Blue belief of the Red scout", |w| w.believed().spread(SCOUT).round() as f64)
        .observe("the chance on the Blue belief of the Red scout near the first Blue drone", |w| {
            let blue = w.game.drones[w.game.drone(Team::Blue, 0)].at;
            (100.0 * w.believed().chance_within(SCOUT, blue, w.game.rules.drone_vision)).round() as f64
        })
        .observe("the batteries", |w| if w.game.rules.standard_battery > 0.0 { "on" } else { "off" })
        .arrange("the batteries", |w, v| {
            let on = v.as_str() == Some("on");
            // The batteries of the place's rules.
            let place = if w.game.rules.place == Place::Alpine { Rules::alpine() } else { Rules::default() };
            let r = &mut w.game.rules;
            (r.light_battery, r.standard_battery, r.heavy_battery) =
                if on { (place.light_battery, place.standard_battery, place.heavy_battery) } else { (0.0, 0.0, 0.0) };
            w.game.fill_batteries();
            // The commander plays by the same rules.
            w.blue = Commander::new(w.game.rules);
        })
        .observe("the battery of the first Blue drone", |w| tenth(w.game.battery[w.game.drone(Team::Blue, 0)]))
        .arrange("the battery of the first Blue drone", |w, v| {
            let i = w.game.drone(Team::Blue, 0);
            w.game.battery[i] = v.as_f64().unwrap() as f32;
            w.game.reported[i] = w.game.battery[i];
        })
        .observe("the battery of the first Blue drone on the Blue map", |w| {
            tenth(w.game.view(Team::Blue).drones[0].battery)
        })
        .observe("the condition of the first Blue drone", |w| match w.game.drones[w.game.drone(Team::Blue, 0)].phase {
            Phase::Flying => "flying",
            Phase::Ground => "on the ground",
            Phase::Down => "down",
        })
        // The v4 rules: the battery swap, airframes and the loadout.
        .observe("the battery swap", |w| if w.game.rules.swap_time > 0.0 { "on" } else { "off" })
        .arrange("the battery swap", |w, v| {
            let v4 = Rules::v4();
            let on = v.as_str() == Some("on");
            let before = w.game.rules;
            let r = &mut w.game.rules;
            (r.swap_time, r.base_recharge) =
                if on { (v4.swap_time, v4.base_recharge) } else { (0.0, Rules::default().base_recharge) };
            // The commander plays by the same rules: a new one only if they changed, so that what
            // other Givens put in its hand stays.
            if w.game.rules != before {
                w.blue = Commander::new(w.game.rules);
            }
        })
        .on("the first Blue drone circles over its base for 25 seconds", |w| w.run(25.0))
        .on("the first Blue drone lands at its base", |w| {
            let i = w.game.drone(Team::Blue, 0);
            let base = w.game.map.bases[0];
            w.put(i, base, None);
        })
        .observe("the canopy", |w| if w.game.rules.canopy_range > 0.0 { "on" } else { "off" })
        .arrange("the canopy", |w, v| {
            let (v4, on) = (Rules::v4(), v.as_str() == Some("on"));
            let r = &mut w.game.rules;
            (r.canopy_range, r.relay_range) = if on { (v4.canopy_range, v4.relay_range) } else { (0.0, 0.0) };
            w.game.look();
        })
        .observe("the payload of the second Blue drone", |w| match w.game.drones[w.game.drone(Team::Blue, 1)].payload {
            Payload::Relay => "a relay",
            _ => "a camera",
        })
        .arrange("the payload of the second Blue drone", |w, v| {
            let i = w.game.drone(Team::Blue, 1);
            w.game.drones[i].payload = if v.as_str() == Some("a relay") { Payload::Relay } else { Payload::Camera };
            w.game.look();
        })
        .observe("the tags", |w| if w.game.rules.tag_range > 0.0 { "on" } else { "off" })
        .arrange("the tags", |w, v| {
            let (v4, on) = (Rules::v4(), v.as_str() == Some("on"));
            let r = &mut w.game.rules;
            (r.tag_range, r.tags, r.chase_speed) =
                if on { (v4.tag_range, v4.tags, v4.chase_speed) } else { (0.0, 0, 0.0) };
        })
        .observe("the payload of the first Blue drone", |w| {
            payload_name(w.game.drones[w.game.drone(Team::Blue, 0)].payload)
        })
        .arrange("the payload of the first Blue drone", |w, v| {
            let i = w.game.drone(Team::Blue, 0);
            w.game.drones[i].payload = payload(v);
        })
        .observe("the payload of the Red scout", |w| payload_name(w.game.drones[w.scout()].payload))
        .arrange("the payload of the Red scout", |w, v| {
            let i = w.scout();
            w.game.drones[i].payload = payload(v);
            w.game.look();
        })
        .on("the Red scout circles near the Blue home tower for 10 seconds", |w| w.run(10.0))
        .observe("the taskings", |w| if w.game.rules.taskings { "on" } else { "off" })
        .arrange("the taskings", |w, v| w.game.rules.taskings = v.as_str() == Some("on"))
        .observe("the tasking", |w| {
            let west = w.game.tower("west");
            match w.game.taskings.first() {
                Some(t) if t.tower == west => match (t.from - w.game.time).round() as i32 {
                    d if d <= 0 => "on the west tower now",
                    30 => "on the west tower in 30 seconds",
                    90 => "on the west tower in 90 seconds",
                    _ => "none",
                },
                _ => "none",
            }
        })
        .arrange("the tasking", |w, v| {
            if !w.has("west") {
                return;
            }
            let west = w.game.tower("west");
            let now = w.game.time;
            w.game.taskings = match v.as_str() {
                Some("on the west tower now") => vec![recreation_towers::Tasking::at(west, now)],
                Some("on the west tower in 30 seconds") => vec![recreation_towers::Tasking::at(west, now + 30.0)],
                Some("on the west tower in 90 seconds") => vec![recreation_towers::Tasking::at(west, now + 90.0)],
                _ => vec![],
            };
        })
        .observe("the tasking of the west tower on the Blue map", |w| {
            let west = w.game.tower("west");
            if w.game.view(Team::Blue).taskings.iter().any(|t| t.tower == west) { "announced" } else { "unknown" }
        })
        .on("the tasking runs for 10 seconds", |w| w.run(10.0))
        .observe("the fronts", |w| if w.game.rules.fronts { "on" } else { "off" })
        .arrange("the fronts", |w, v| w.game.rules.fronts = v.as_str() == Some("on"))
        .observe("the front", |w| {
            let home = w.game.map.towers[0];
            match w.game.fronts.first() {
                Some(f) if f.at == home && f.until <= w.game.time => "over the Blue home tower, passed",
                Some(f) if f.at == home && f.from > w.game.time => "over the Blue home tower in 2 minutes",
                Some(f) if f.at == home => "over the Blue home tower now",
                _ => "none",
            }
        })
        .arrange("the front", |w, v| {
            let (home, now) = (w.game.map.towers[0], w.game.time);
            w.game.fronts = match v.as_str() {
                Some("over the Blue home tower now") => {
                    vec![recreation_towers::Front::over(home, now - 1.0, now + 120.0)]
                }
                Some("over the Blue home tower, passed") => {
                    vec![recreation_towers::Front::over(home, now - 200.0, now - 1.0)]
                }
                Some("over the Blue home tower in 2 minutes") => {
                    vec![recreation_towers::Front::over(home, now + 120.0, now + 240.0)]
                }
                _ => vec![],
            };
            w.weather_all_along();
        })
        .observe("the front on the Blue map", |w| {
            if w.game.view(Team::Blue).fronts.is_empty() { "unknown" } else { "forecast" }
        })
        .observe("the faults", |w| if w.game.rules.faults { "on" } else { "off" })
        .arrange("the faults", |w, v| w.game.rules.faults = v.as_str() == Some("on"))
        .observe("the fault of the first Blue drone", |w| {
            fault_name(w.game.faults[w.game.drone(Team::Blue, 0)].map(|f| f.0))
        })
        .arrange("the fault of the first Blue drone", |w, v| {
            let i = w.game.drone(Team::Blue, 0);
            w.game.faults[i] = None;
            w.game.fault_known[i] = None;
            if let Some(kind) = fault(v) {
                w.game.fail(i, kind);
            }
            w.game.look();
        })
        .observe("the fault of the first Blue drone on the Blue map", |w| {
            fault_name(w.game.view(Team::Blue).drones[0].fault)
        })
        .on("the first Blue drone has a battery fault", |w| {
            let i = w.game.drone(Team::Blue, 0);
            w.game.fail(i, recreation_towers::FaultKind::Battery);
            w.game.look();
        })
        .observe("the cloud base", |w| match w.game.weather.cloud_base {
            0.0 => "none".to_string(),
            c => format!("{c:.0} m"),
        })
        .arrange("the cloud base", |w, v| {
            w.game.weather.cloud_base = if v.as_str() == Some("40 m") { 40.0 } else { 0.0 };
            w.weather_all_along();
        })
        .observe("the visibility", |w| match w.game.weather.visibility {
            0.0 => "unlimited".to_string(),
            m => format!("{m:.0} m"),
        })
        .arrange("the visibility", |w, v| {
            w.game.weather.visibility = if v.as_str() == Some("80 m") { 80.0 } else { 0.0 };
            w.weather_all_along();
        })
        .observe("the jammers", |w| if w.game.rules.jam_bubble > 0.0 { "on" } else { "off" })
        .arrange("the jammers", |w, v| {
            let (v4, on) = (Rules::v4(), v.as_str() == Some("on"));
            let r = &mut w.game.rules;
            (r.jam_bubble, r.jam_found, r.jam_drain) =
                if on { (v4.jam_bubble, v4.jam_found, v4.jam_drain) } else { (0.0, 0.0, 0.0) };
            w.game.look();
        })
        .on("the first Blue drone jams for 10 seconds", |w| w.run(10.0))
        .observe("the tags left of the first Blue drone", |w| w.game.tags_left[w.game.drone(Team::Blue, 0)] as f64)
        .arrange("the tags left of the first Blue drone", |w, v| {
            let i = w.game.drone(Team::Blue, 0);
            w.game.tags_left[i] = v.as_f64().unwrap_or(0.0) as u32;
        })
        .observe("the condition of the Red scout", |w| match w.game.drones[w.scout()].phase {
            Phase::Flying => "flying",
            Phase::Ground => "on the ground",
            Phase::Down => "down",
        })
        .observe("the payload of the first Blue drone on the Red map", |w| {
            let k = 0;
            let v = w.game.view(Team::Red);
            match v.enemies.iter().find(|e| e.k == k).and_then(|e| e.payload) {
                Some(Payload::Tagger) => "a tagger",
                _ => "unknown",
            }
        })
        .arrange("the payload of the first Blue drone on the Red map", |w, v| {
            let i = w.game.drone(Team::Blue, 0);
            w.game.revealed[i] = v.as_str() == Some("a tagger");
        })
        // The two meet where the Givens put the first Blue drone: 5 m apart, or the Blue drone 7 m
        // above a scout under the trees (already placed so).
        .on("the first Blue drone closes on the Red scout", |w| {
            let (blue, scout) = (w.game.drones[w.game.drone(Team::Blue, 0)], w.scout());
            let under = w.scout_place.is_some_and(|(n, _)| n.starts_with("low under the trees"));
            if !under {
                w.put(scout, blue.at + Vec2::new(5.0, 0.0), Some(blue.alt));
            }
            w.run(1.0);
        })
        .on("the first Blue drone waits on the ground for its swap", |w| w.run(30.0))
        // At 22 m/s, faster than a cruise: the referee knows only the drone's speed.
        .on("the first Blue drone chases for 10 seconds", |w| {
            let i = w.game.drone(Team::Blue, 0);
            w.game.drones[i].vel = Vec2::new(22.0, 0.0);
            w.run(10.0);
        })
        .on("the first Blue drone circles the west tower for 20 seconds", |w| w.run(20.0))
        .observe("the direction finding", |w| if w.game.rules.df_range > 0.0 { "on" } else { "off" })
        .arrange("the direction finding", |w, v| {
            w.game.rules.df_range = if v.as_str() == Some("on") { Rules::v4().df_range } else { 0.0 };
            w.game.look();
        })
        .observe("the emission of the first Blue drone", |w| posture_name(w.game.posture[w.game.drone(Team::Blue, 0)]))
        .arrange("the emission of the first Blue drone", |w, v| {
            let i = w.game.drone(Team::Blue, 0);
            w.game.posture[i] = posture(v);
            w.game.look();
        })
        .observe("the emission of the Red scout", |w| posture_name(w.game.posture[w.scout()]))
        .arrange("the emission of the Red scout", |w, v| {
            let i = w.scout();
            w.game.posture[i] = posture(v);
            // Arranged, it has been so all along: Blue has no record of a quiet scout that it never saw.
            if w.game.posture[i] == Posture::Quiet {
                w.game.maps[Team::Blue.index()].drones[i] = None;
            }
            w.game.look();
        })
        .observe("the bearings on the Red scout", |w| {
            w.game.maps[Team::Blue.index()].bearings.iter().filter(|b| b.drone == w.scout()).count() as f64
        })
        .on("the first Blue drone flies quiet for 10 seconds", |w| w.run(10.0))
        .on("the first Blue drone flies to the west circle", |w| {
            let i = w.game.drone(Team::Blue, 0);
            let at = w.game.map.towers[1] + Vec2::new(40.0, 0.0);
            w.put(i, at, Some(LOW));
            w.run(10.0);
        })
        .observe("the airframes", |w| if w.game.rules.finite_airframes { "finite" } else { "unlimited" })
        .arrange("the airframes", |w, v| {
            let v4 = Rules::v4();
            let finite = v.as_str() == Some("finite");
            let before = w.game.rules;
            let r = &mut w.game.rules;
            (r.finite_airframes, r.spare_time) = if finite { (true, v4.spare_time) } else { (false, 0.0) };
            if w.game.rules != before {
                w.blue = Commander::new(w.game.rules);
            }
        })
        .observe("the spares of Blue", |w| w.game.spares[Team::Blue.index()].len() as f64)
        .arrange("the spares of Blue", move |w, v| {
            w.game.spares[Team::Blue.index()] = vec![Airframe::plain(Class::Standard); count(v)];
        })
        .observe("the loadout of Blue", |w| w.loadout.0.clone())
        .arrange("the loadout of Blue", |w, v| {
            let squad = Loadout::squad(&w.game.rules);
            let words = v.as_str().unwrap_or_default().to_string();
            let airframes = match words.as_str() {
                "today's squad and a light spare" => {
                    [squad.airframes.clone(), vec![Airframe::plain(Class::Light)]].concat()
                }
                "seven standard drones" => vec![Airframe::plain(Class::Standard); 7],
                "five heavy drones" => vec![Airframe::plain(Class::Heavy); 5],
                _ => squad.airframes,
            };
            w.loadout = (words, Loadout { airframes });
        })
        .observe("the cost of the Blue loadout", |w| {
            if w.loadout.1.check(&Rules::v4()).is_ok() { "within the budget" } else { "over the budget" }
        })
        // Standing orders.
        .observe("the order that the first Blue drone flies", |w| w.say(w.told.order))
        .arrange("the order that the first Blue drone flies", |w, v| {
            let tower = v.as_str().and_then(|v| v.strip_prefix("take the ")).and_then(|v| v.strip_suffix(" tower"));
            w.told.order = match (tower, v.as_str()) {
                (Some(t), _) => Some(Order::Take(w.game.tower(t))),
                (_, Some("hold")) => Some(Order::Hold),
                (_, Some("go home")) => Some(Order::Home),
                _ => None,
            };
        })
        .observe("the standing order of the first Blue drone", |w| match w.told.standing() {
            None => "none".to_string(),
            Some(s) => format!("{} after {} s", w.say(Some(s.then)), s.after),
        })
        .arrange("the standing order of the first Blue drone", |w, v| {
            let standing = match v.as_str() {
                Some("hold after 5 s") => Some(Standing { after: 5.0, then: Order::Hold }),
                Some("go home after 5 s") => Some(Standing { after: 5.0, then: Order::Home }),
                Some("hold after 30 s") => Some(Standing { after: 30.0, then: Order::Hold }),
                _ => None,
            };
            w.told.queue = standing.map(Queued::from).into_iter().collect();
            w.told.taken = 0;
        })
        // The queue.
        .observe("the queue of the first Blue drone", |w| {
            if w.told.queue.is_empty() {
                return "none".to_string();
            }
            let entries: Vec<String> = w
                .told
                .queue
                .iter()
                .map(|q| {
                    let order = w.say(Some(q.order));
                    match q.when {
                        When::Silent(s) => format!("{order} after {s} s"),
                        When::Done => format!("{order} when done"),
                        When::Battery(b) => format!("{order} at {b} s of battery"),
                    }
                })
                .collect();
            entries.join(", then ")
        })
        .arrange("the queue of the first Blue drone", |w, v| {
            let text = v.as_str().unwrap_or("none");
            let queue =
                if text == "none" { vec![] } else { text.split(", then ").map(|e| w.parse_queued(e)).collect() };
            w.told.queue = queue;
            w.told.taken = 0;
        })
        .observe("the number of instructions in the queue of the first Blue drone", |w| w.told.queue.len() as f64)
        .on("the first Blue drone is given the order to hold with a queue of five instructions", |w| {
            w.told.give_queue(Order::Hold, vec![Queued::done(Order::Home); 5]);
        })
        .on("the first Blue drone is given the order to hold", |w| w.told.give(Order::Hold, None))
        // The mountains.
        .observe("the mountains at the east edge of the field", |w| w.mountains_at(Vec2::new(0.0, 600.0)))
        .observe("the mountains at the west edge of the field", |w| w.mountains_at(Vec2::new(0.0, -600.0)))
        .observe("the mountains at the bases, the towers and the lake", |w| {
            let m = &w.game.map;
            m.bases
                .iter()
                .chain(&m.towers)
                .chain(m.lakes.iter().map(|l| &l.at))
                .map(|&p| w.mountains_at(p))
                .fold(0.0, f64::max)
        })
        .observe("the way round the edge of the field from base to base", |w| {
            if w.game.map.edge_open(w.game.rules.ceiling) { "open" } else { "closed" }
        })
        .on("the first Blue drone is sent to a point in the mountains", |w| w.send_blue(Vec2::new(0.0, 580.0), false))
        .observe("the point that the first Blue drone flies to", |w| {
            if w.sent_point_clear() { "clear of the mountains" } else { "in the mountains" }
        })
        .on_reset(|w| *w = World::new())
        // Blue's map, as the commander app draws it, with the computer commander's orders.
        .on_screenshot(|w| {
            let mut view = w.game.view(Team::Blue);
            for d in &mut view.drones {
                d.order = w.blue.order(d.k);
            }
            Screenshot::svg(recreation_towers::svg::map_svg(&view, &w.game.rules))
        })
}

fn posture(v: &Value) -> Posture {
    match v.as_str() {
        Some("quiet") => Posture::Quiet,
        Some("jamming") => Posture::Jam,
        _ => Posture::Loud,
    }
}

fn posture_name(p: Posture) -> &'static str {
    match p {
        Posture::Loud => "loud",
        Posture::Quiet => "quiet",
        Posture::Jam => "jamming",
    }
}

fn payload(v: &Value) -> Payload {
    match v.as_str() {
        Some("a tagger") => Payload::Tagger,
        Some("a jammer") => Payload::Jammer,
        Some("a relay") => Payload::Relay,
        _ => Payload::Camera,
    }
}

fn payload_name(p: Payload) -> &'static str {
    match p {
        Payload::Camera => "a camera",
        Payload::Tagger => "a tagger",
        Payload::Jammer => "a jammer",
        Payload::Relay => "a relay",
    }
}

fn fault(v: &Value) -> Option<recreation_towers::FaultKind> {
    use recreation_towers::FaultKind::*;
    match v.as_str() {
        Some("battery") => Some(Battery),
        Some("GPS") => Some(Gps),
        Some("link") => Some(Link),
        _ => None,
    }
}

fn fault_name(f: Option<recreation_towers::FaultKind>) -> &'static str {
    use recreation_towers::FaultKind::*;
    match f {
        None => "none",
        Some(Battery) => "battery",
        Some(Gps) => "GPS",
        Some(Link) => "link",
    }
}

fn suite() -> Acceptance {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../expectations");
    Acceptance::load(&dir).unwrap_or_else(|e| panic!("{e}")).with_coverage()
}

#[test]
fn every_test_of_the_section_passes_with_no_window() {
    let a = suite();
    let section = a.suite.sections.iter().find(|s| s.slug == "towers").expect("a towers section").id;
    let ours = a.suite.subtree(section);
    let report = a.run(&mut bindings(), &RunOptions { share_starts: false, ..Default::default() });
    let ran: Vec<_> = a.plans.iter().zip(&report.results).filter(|(p, _)| ours.contains(&p.section)).collect();
    for (p, r) in &ran {
        println!("{:?} {} {:?}", r.status, p.title, r.start.error);
        for (step, sr) in p.steps.iter().zip(&r.steps) {
            for (c, cr) in step.checks.iter().zip(&sr.checks) {
                let var = a.suite.vocabulary.var(c.var);
                println!("    {}: {:?}", var.describe(&c.expect), cr.observed.as_ref().map(|v| v.to_string()));
            }
        }
    }
    println!("{}", report.failures(&a.suite, &a.plans));
    let passed = ran.iter().filter(|(_, r)| r.status == Status::Passed).count();
    assert!(passed >= 30, "only {passed} tests of the section ran and passed");
    // The game server's tests are not this driver's: they stay "not supported yet" here.
    let not_passed: Vec<_> = ran
        .iter()
        .filter(|(_, r)| r.status == Status::Failed)
        .map(|(p, r)| format!("{:?} {}", r.status, p.title))
        .collect();
    assert!(not_passed.is_empty(), "{passed} passed; these did not:\n{}", not_passed.join("\n"));
}

/// Every expectation of the v4 rules is tested: the coverage planner skips one that it cannot
/// make a clean plan for, and a skipped rule would not show as a failure.
#[test]
fn every_expectation_of_the_v4_rules_is_tested_and_passes() {
    const V4: &[&str] = &[
        "19-logistics.expect",
        "20-canopy.expect",
        "21-emission.expect",
        "22-fight.expect",
        "23-jammer.expect",
        "24-weather.expect",
        "25-taskings.expect",
        "26-fronts.expect",
        "27-faults.expect",
        // Not a v4 rule: the commander and a person who flies one of its drones.
        "28-pilots.expect",
        // Not a v4 rule: the game in the Alpine Valley of the simulator.
        "alpine/01-ground.expect",
        "alpine/02-draw.expect",
        "alpine/03-scouting.expect",
        "alpine/04-seasons.expect",
        "alpine/05-search.expect",
        "alpine/06-scale.expect",
    ];
    let a = suite();
    let report = a.run(&mut bindings(), &RunOptions { share_starts: false, ..Default::default() });
    let by = expectation_story::coverage(&a.suite, &a.plans);
    let mut untested = vec![];
    for e in a.suite.expectations.iter().filter(|e| V4.iter().any(|f| e.span.file.ends_with(f))) {
        let passed = by[e.id.0 as usize].iter().any(|&(p, _)| report.results[p].status == Status::Passed);
        if !passed {
            let tried: Vec<_> =
                by[e.id.0 as usize].iter().map(|&(p, _)| format!("{:?}", report.results[p].status)).collect();
            untested.push(format!("{} (plans: {})", e.name, tried.join(", ")));
        }
    }
    println!("{}", report.failures(&a.suite, &a.plans));
    assert!(untested.is_empty(), "not tested, or not passed:\n{}", untested.join("\n"));
}

/// The same, with pictures of Blue's map. With SIM001_DOCS=DIR the results and pictures go into
/// the project's docs, beside the other runners'.
#[test]
fn the_section_documents_itself_with_pictures_of_the_map() {
    let a = suite();
    let published = std::env::var("SIM001_DOCS").ok().map(std::path::PathBuf::from);
    let out = published.clone().unwrap_or_else(|| Path::new(env!("CARGO_TARGET_TMPDIR")).join("towers_docs"));
    let report =
        a.run(&mut bindings(), &RunOptions { docs_dir: Some(out.clone()), share_starts: false, ..Default::default() });
    if published.is_some() {
        a.publish(&out, "towers", &report).unwrap();
    } else {
        a.docs(Some(&report)).write(&out).unwrap();
    }
    // After 20 s with each team holding its home tower, the map shows 20 points each.
    let shot = out.join("screenshots/towers--rules--coverage--one-drone-takes-a-neutral-tower-in-20-seconds/01.svg");
    let svg = std::fs::read_to_string(&shot).unwrap_or_else(|e| panic!("{}: {e}", shot.display()));
    assert!(svg.contains("BLUE 20") && svg.contains("RED 20"), "the score after 20 s with a home tower each: {svg}");
}

/// The queue's expectations (`17-queue.expect`) played by hand: the suite's coverage runs only a
/// few expectations of a section, and these must all hold.
mod queue {
    use super::*;

    const BOTH: &str = "take the east tower after 5 s, then take the west tower when done";
    const THEN_HOME: &str = "take the east tower after 5 s, then go home when done";

    /// The centre tower is Red's (a radio shadow 200 m across), the east tower is `east`'s, and
    /// the first Blue drone flies `queue` 190 m from the centre tower, where its camera sees the
    /// east tower.
    fn world(east: Option<Team>, queue: &str) -> World {
        let mut w = World::new();
        w.blue_holds(2);
        w.hold("west", &Value::from("neutral"));
        w.hold("centre", &Value::from("held by Red"));
        w.hold("east", &Value::from(holder_name(east)));
        w.place_blue(&Value::from("190 m from the centre tower"));
        w.told.order = Some(Order::Take(w.game.tower("centre")));
        w.told.queue = queue.split(", then ").map(|e| w.parse_queued(e)).collect();
        w
    }

    #[test]
    fn a_drone_out_of_contact_keeps_its_order_until_its_first_instruction_is_due() {
        let mut w = world(Some(Team::Blue), BOTH);
        w.run(3.0);
        assert_eq!(w.say(w.told.order), "take the centre tower");
    }

    #[test]
    fn a_drone_out_of_contact_works_down_its_queue() {
        let mut w = world(Some(Team::Blue), BOTH);
        w.run(10.0);
        assert_eq!(w.say(w.told.order), "take the west tower");
    }

    #[test]
    fn a_drone_waits_for_the_order_before_an_instruction_to_be_done() {
        let mut w = world(None, THEN_HOME);
        w.run(10.0);
        assert_eq!(w.say(w.told.order), "take the east tower");
    }

    #[test]
    fn a_drone_that_is_done_with_its_queue_flies_home() {
        let mut w = world(Some(Team::Blue), THEN_HOME);
        w.run(10.0);
        assert_eq!(w.say(w.told.order), "go home");
    }

    #[test]
    fn an_order_is_done_when_the_camera_of_the_drone_sees_that_it_is_done() {
        let mut w = World::new();
        w.hold("Red home", &Value::from("held by Red"));
        w.hold("east", &Value::from("held by Blue"));
        w.place_blue(&Value::from("near the Red home tower"));
        w.told.order = Some(Order::Take(w.game.tower("east")));
        w.told.queue = vec![w.parse_queued("go home when done")];
        w.run(10.0);
        assert_eq!(w.say(w.told.order), "take the east tower");
    }
}

/// The advice expectations (`18-advice.expect`) played by hand: the suite's coverage reaches only some
/// of them (the last two are only arranged and visited there), and all must hold.
mod advice {
    use super::*;

    fn red_home(w: &World) -> Option<Order> {
        Some(Order::Take(w.game.tower("Red home")))
    }

    #[test]
    fn a_proposal_that_gains_enough_is_taken() {
        let mut w = World::new();
        w.propose(48.0, 60.0, 0.0);
        w.blue_decides();
        assert_eq!(w.blue.order(0), red_home(&w));
    }

    #[test]
    fn a_proposal_that_gains_little_is_not_taken() {
        let mut w = World::new();
        w.propose(30.0, 60.0, 0.0);
        w.blue_decides();
        assert_eq!(w.say(w.blue.order(0)), "take the west tower");
    }

    #[test]
    fn a_stale_proposal_is_not_taken() {
        let mut w = World::new();
        w.propose(48.0, 5.0, 0.0);
        w.run(10.0);
        w.blue_decides();
        assert_ne!(w.blue.order(0), red_home(&w));
        assert_eq!(w.say(w.blue.order(0)), "take the west tower");
    }

    #[test]
    fn a_proposal_for_a_tower_that_the_team_holds_now_is_not_taken() {
        let mut w = World::new();
        w.blue_holds(2);
        w.hold("west", &Value::from("neutral"));
        w.hold("Red home", &Value::from("held by Blue"));
        w.propose(48.0, 60.0, 3.0);
        w.blue_decides();
        assert_eq!(w.say(w.blue.order(0)), "take the west tower");
    }

    #[test]
    fn a_commander_with_no_advisor_does_not_think_ahead() {
        let west = Some(Order::Take(World::new().game.tower("west")));
        let (order, proposed) = sits_at_west(false);
        assert_eq!(order, west);
        assert!(proposed.is_empty(), "no advisor, no proposal: {proposed:?}");
        // The same fight, with the lookahead for an advisor: it proposes a free tower for the
        // first drone (and the commander takes it only if it gains enough).
        let (_, proposed) = sits_at_west(true);
        assert!(proposed.iter().any(|p| p.drone == 0 && Some(p.order) != west), "{proposed:?}");
    }

    fn sits_at_west(lookahead: bool) -> (Option<Order>, Vec<Proposal>) {
        let mut w = World::new();
        w.blue = Commander::new(w.game.rules).with_lookahead(lookahead);
        let west = w.game.tower("west");
        w.hold("west", &Value::from("held by Red"));
        w.blue.assign(0, Some(Order::Take(west)));
        for k in 0..2 {
            let i = w.game.drone(Team::Red, k);
            let at = w.game.towers[west].at;
            w.put(i, at, Some(ALT));
        }
        w.place_blue(&Value::from("190 m from the centre tower"));
        for _ in 0..15 {
            w.blue_decides();
            w.run(1.0);
        }
        w.blue_decides();
        assert_eq!(w.blue.advisors(), usize::from(lookahead));
        let proposed = w.blue.board().entries().iter().filter_map(|e| e.as_proposal().cloned()).collect();
        (w.blue.order(0), proposed)
    }
}

//! Towers: two teams of drones fight for radio towers (see plans/towers.md and
//! expectations/09-towers).
//!
//! A drone counts for a tower while it flies in the tower's circle. Each tower has a control,
//! from −1 (Red) to +1 (Blue), that moves towards the team with more drones in the circle; a team
//! holds the tower when the control gets to its end, and loses it when the control gets back to 0.
//! A held tower scores a point a second. Each team sees round its drones, its base and its towers,
//! and keeps a map of what it last saw: the rest of the field is in fog. The field is a forest with
//! lanes ([`map`]): the trees hide a drone that flies below them. A tower that a team holds blocks
//! the radio of the enemy within [`Rules::jam_radius`]: a drone there is out of contact. Tall mountains
//! stand round the edge of the field.
//!
//! The referee only needs where each drone is and whether it flies; the host moves the drones.
//! Positions are on the field: north and east of its centre (m), and a height above it (m).

mod actors;
mod advice;
mod advisor;
mod belief;
mod commander;
mod edge;
mod filter;
pub mod flight;
pub mod ground;
mod instruction;
mod loadout;
mod lookahead;
pub mod map;
mod planner;
pub mod record;
mod search;
pub mod seat;
pub mod svg;
mod view;

pub use actors::{Autopilot, Command, Directive, OnBoard, Unit};
pub use advice::{Advise, Aim, Board, Deep, Entry, EntryKind, FOLLOW, Hand, Intent, LEAVE, Lookahead, Proposal};
pub use advisor::{Advice, AdviceKind, Advisor};
pub use belief::Belief;
pub use commander::{ADVICE_MARGIN, Commander, CommanderTuning};
pub use edge::{EdgeObs, EnemySeen, TowerSeen};
pub use filter::LinkFilter;
pub use instruction::{Instruction, MAX_QUEUE, Queued, Standing, When, queue_of};
pub use loadout::{Airframe, Loadout, MAX_AIRFRAMES, Payload};
pub use lookahead::Model;
pub use map::Map;
pub use planner::Planner;
pub use view::{EnemyDrone, Order, OwnDrone, Sites, TeamView, TowerView, Umpire};

use glam::Vec2;
use serde::{Deserialize, Serialize};

/// What a tower is: the map fixes it. The kinds differ in how far their radio shadow goes, how
/// far they see and how many points they give ([`Rules::shadow`], [`Rules::vision`],
/// [`Rules::points`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    /// A home tower.
    #[default]
    Fort,
    /// The centre tower: the widest shadow, the longest sight and the most points.
    Spire,
    /// A flank tower: a narrow shadow, and it recharges the drones.
    Depot,
    /// A small tower on a lane of the chain, between two bigger ones: a shadow of 50 m.
    Outpost,
}

/// A side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Team {
    Blue,
    Red,
}

impl Team {
    pub const BOTH: [Team; 2] = [Team::Blue, Team::Red];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn other(self) -> Team {
        match self {
            Team::Blue => Team::Red,
            Team::Red => Team::Blue,
        }
    }

    /// The end of the control bar that is this team's: +1 for Blue, −1 for Red.
    pub fn sign(self) -> f32 {
        match self {
            Team::Blue => 1.0,
            Team::Red => -1.0,
        }
    }
}

/// What a drone is: its weight in a tower's circle, and the plane it flies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Class {
    /// The DeepSpace Seeker 3 quadcopter.
    Light,
    /// The HEEWING T1-S VTOL.
    Standard,
    /// The HEEWING T2 Cruza VTOL.
    Heavy,
}

impl Class {
    /// How many drones one of this class counts for, taking a tower.
    pub fn weight(self) -> f32 {
        match self {
            Class::Light => 0.5,
            Class::Standard => 1.0,
            Class::Heavy => 2.0,
        }
    }

    /// The plane (`simulation_aircraft`) a drone of this class flies.
    pub fn aircraft(self) -> &'static str {
        match self {
            Class::Light => "seeker3",
            Class::Standard => "t1s-vtol",
            Class::Heavy => "t2-cruza",
        }
    }

    /// What the aircraft weighs (kg), as the simulation flies it.
    pub fn mass_kg(self) -> f32 {
        match self {
            Class::Light => 0.28,
            Class::Standard => 1.10,
            Class::Heavy => 3.0,
        }
    }

    /// What an airframe of this class costs from a [`Loadout`]'s budget.
    pub fn cost(self) -> f32 {
        match self {
            Class::Light => 2.0,
            Class::Standard => 3.0,
            Class::Heavy => 4.0,
        }
    }

    /// A word for the commander's map.
    pub fn name(self) -> &'static str {
        match self {
            Class::Light => "light",
            Class::Standard => "standard",
            Class::Heavy => "heavy",
        }
    }
}

/// The numbers of the game. To tune, not measurements.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    /// The field: a circle round its centre (m), the AGENT fence.
    pub field_radius: f32,
    /// From the centre to each base (m): Blue's to the south, Red's to the north.
    pub base_distance: f32,
    /// From the centre to each home tower (m), towards its base.
    pub home_distance: f32,
    /// From the centre to the flank towers, about (m): the map puts each a little off.
    pub tower_distance: f32,
    /// The height of the trees' crowns, about (m): a drone lower than this is hidden by them.
    pub treetop: f32,
    /// How far an eye above the treetops sees a drone below them, looking down through a lane or
    /// a clearing (m, across).
    pub look_down: f32,
    /// Drones in each team.
    pub drones: usize,
    /// The class of each team's drone `k`: three standard drones, a heavy one and a light one.
    pub squad: [Class; 5],
    /// A tower's circle: a drone counts within this distance across (m)...
    pub circle_radius: f32,
    /// ...and below this height (m): the treetops. Only a low drone takes a tower.
    pub circle_ceiling: f32,
    /// One drone more in the circle takes the control from 0 to its end in this time (s).
    pub capture_time: f32,
    /// A circle with nobody in it drifts back across the whole bar in this time (s); 0 for no drift.
    pub decay_time: f32,
    /// The score that wins.
    pub win_score: f32,
    /// The points each second for a held tower: a fort or a depot, and the spire.
    pub tower_score: f32,
    pub spire_score: f32,
    /// How long a game lasts (s).
    pub duration: f32,
    /// A fort that a team holds blocks the radio of the enemy this far round it (m, across), at
    /// all heights. A spire and a depot block it as far as their own radii.
    pub jam_radius: f32,
    pub spire_jam_radius: f32,
    pub depot_jam_radius: f32,
    pub outpost_jam_radius: f32,
    /// A drone in a radio shadow is in contact if a friend in contact is this near (m, across); 0 for
    /// no relay.
    pub mesh_range: f32,
    /// A relay may be a chain: a drone is in contact through at most this many friends in a row (1:
    /// only a friend that is in contact on its own relays).
    pub mesh_hops: u32,
    /// A drone out of contact this long has lost its link (s): it flies home by itself.
    pub link_timeout: f32,
    /// The battery of a light, a standard and a heavy drone (s of flight); 0 for no battery.
    pub light_battery: f32,
    pub standard_battery: f32,
    pub heavy_battery: f32,
    /// A drone in a tower circle uses this much more battery each second (s) for each unit of
    /// enemy weight in the circle.
    pub contest_drain: f32,
    /// A drone recharges this much each second (s) over its own base (within `pad_radius`, m
    /// across), and in the circle of a depot its team holds, if the circle is not contested.
    pub base_recharge: f32,
    pub depot_recharge: f32,
    pub pad_radius: f32,
    /// A drone with an empty battery is back at its base after this long (s).
    pub respawn_time: f32,
    /// A drone out of contact with no standing order flies home when its battery gets to this (s).
    pub bingo: f32,
    /// The highest a drone flies (m): the AGENT ceiling. The mountains are higher.
    pub ceiling: f32,
    /// How far a team sees round a tower it holds, a drone and its base (m, across).
    pub tower_vision: f32,
    pub spire_vision: f32,
    pub drone_vision: f32,
    pub base_vision: f32,
    /// Where the towers stand.
    #[serde(default)]
    pub layout: map::LayoutKind,
    /// Where the game is played: the valley of Towers, or the Alpine Valley.
    #[serde(default)]
    pub place: ground::Place,
    /// The seed that a game in a place not made for the game (the Alpine Valley) is drawn from:
    /// where its bases and its towers are. The same seed draws the same game.
    #[serde(default)]
    pub draw: u64,
    /// The season of a place that has one (the Alpine Valley): how it looks, not how it plays.
    #[serde(default)]
    pub season: ground::Season,
    /// A team does not know where the towers and the enemy base are until it sees them
    /// (expectations/09-towers/alpine/03-scouting.expect). On in the Alpine Valley.
    #[serde(default)]
    pub scouting: bool,
    // The v4 rules (plans/towers-rules-v4.md): each is off at 0 or false, as in today's game.
    /// A drone on the ground at its base this long (s) gets a full battery; 0 for no swap (a drone
    /// on the ground there recharges at [`Rules::base_recharge`] as one over it does).
    #[serde(default)]
    pub swap_time: f32,
    /// A drone that goes down is lost: the next spare of its team's [`Loadout`] takes its place
    /// after [`Rules::spare_time`], and with no spare its place stays empty.
    #[serde(default)]
    pub finite_airframes: bool,
    #[serde(default)]
    pub spare_time: f32,
    /// What a team's [`Loadout`] may cost; 0 for no limit.
    #[serde(default)]
    pub budget: f32,
    /// A drone below the treetops is in contact on its own only this near (m) a radio of its team:
    /// its base or a tower it holds; a friend above the trees in contact relays it this far. 0 for
    /// no canopy (a low drone is in contact as a high one is).
    #[serde(default)]
    pub canopy_range: f32,
    /// A friend with a relay carries the radio this far (m), in the forest and into a radio shadow.
    #[serde(default)]
    pub relay_range: f32,
    /// A fort or the spire that a team holds takes a bearing on each loud enemy drone this near
    /// (m); 0 for no direction finding.
    #[serde(default)]
    pub df_range: f32,
    /// A drone with a tagger tags an enemy drone this near (m, in the air); 0 for no tags. It has
    /// [`Rules::tags`] of them, and as many again at each battery swap.
    #[serde(default)]
    pub tag_range: f32,
    #[serde(default)]
    pub tags: u32,
    /// A drone with a tagger that flies faster than this (m/s) chases, and uses twice the battery;
    /// 0 for no such rule.
    #[serde(default)]
    pub chase_speed: f32,
    /// To try (plans/towers-rules-v4-results.md, step 9): a tag downs the tagger too (a net).
    #[serde(default)]
    pub tag_net: bool,
    /// A tagger that chases is found from this far (m) by one enemy fort or spire, as a jammer is;
    /// 0 for not.
    #[serde(default)]
    pub chase_found: f32,
    /// What a tagger costs from the budget; 0 for its default price (1).
    #[serde(default)]
    pub tagger_cost: f32,
    /// A tagger tags only a drone it is behind: within this angle (degrees) of its tail; 0 for any.
    #[serde(default)]
    pub tag_cone: f32,
    /// What a heavy drone costs from the budget; 0 for its default price (4).
    #[serde(default)]
    pub heavy_cost: f32,
    /// A drone whose jammer is on cuts the radio of the enemy drones this near (m); 0 for no
    /// jammers. A fort or the spire of the enemy finds it this far ([`Rules::jam_found`], m), and it
    /// uses this much more battery each second ([`Rules::jam_drain`]).
    #[serde(default)]
    pub jam_bubble: f32,
    #[serde(default)]
    pub jam_found: f32,
    #[serde(default)]
    pub jam_drain: f32,
    /// The weather changes from game to game (v4): a host draws a [`Weather`] for each.
    #[serde(default)]
    pub weather: bool,
    /// Higher command gives [`Tasking`]s during the game (events): a host draws them for each.
    #[serde(default)]
    pub taskings: bool,
    /// What a tasking multiplies a tower's points by; 0 for the standard 3.
    #[serde(default)]
    pub tasking_factor: f32,
    /// A weather [`Front`] crosses the valley during the game (events): a host draws one.
    #[serde(default)]
    pub fronts: bool,
    /// Drones fail during the game (events): a host draws when, which and how.
    #[serde(default)]
    pub faults: bool,
}

/// A failure of a drone during the game (events). A battery swap repairs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FaultKind {
    /// A cell fails: 30 % of a full battery goes at once.
    Battery,
    /// The drone cannot hold an orbit: it counts in no circle.
    Gps,
    /// The link drops: out of contact for [`LINK_FAULT`] s.
    Link,
}

/// How long a link fault cuts a drone off (s).
pub const LINK_FAULT: f32 = 30.0;

/// A storm cell during the game: low cloud and poor visibility in a disc that drifts with the wind
/// from `from` to `until` (s of the game). Both teams are told a forecast at the start: where it
/// comes, and when (`told_from`, `told_until`, which may be off by half a minute).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Front {
    /// Where its middle is at `from` (north, east of the centre, m), and how it drifts (m/s).
    pub at: Vec2,
    pub drift: Vec2,
    pub radius: f32,
    pub from: f32,
    pub until: f32,
    pub cloud_base: f32,
    pub visibility: f32,
    pub told_from: f32,
    pub told_until: f32,
}

impl Front {
    /// A front sitting over `at` from `from` to `until`, told exactly.
    pub fn over(at: Vec2, from: f32, until: f32) -> Front {
        Front {
            at,
            drift: Vec2::ZERO,
            radius: 250.0,
            from,
            until,
            cloud_base: 40.0,
            visibility: 100.0,
            told_from: from,
            told_until: until,
        }
    }

    /// Where its middle is at `time`.
    pub fn centre(&self, time: f32) -> Vec2 {
        self.at + self.drift * (time - self.from)
    }
}

/// An order from higher command during the game: a tower is worth `factor` times its points from
/// `from` to `until` (s of the game), and both teams are told at `told`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tasking {
    pub tower: usize,
    pub told: f32,
    pub from: f32,
    pub until: f32,
    pub factor: f32,
}

impl Tasking {
    /// The standard tasking: three times the points for two minutes, told a minute before.
    pub fn at(tower: usize, from: f32) -> Tasking {
        Tasking { tower, told: from - 60.0, from, until: from + 120.0, factor: 3.0 }
    }
}

/// The weather of a game (v4), as both commanders are told it before the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Weather {
    /// A drone at or above this height (m) is in the cloud: it sees nothing and nothing sees it.
    /// 0 for no low cloud.
    pub cloud_base: f32,
    /// No eye sees farther than this (m); 0 for no limit.
    pub visibility: f32,
    /// North, east (m/s).
    pub wind: Vec2,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            field_radius: 600.0,
            base_distance: 520.0,
            home_distance: 430.0,
            tower_distance: 360.0,
            treetop: map::TREE_MIN,
            look_down: 75.0,
            drones: 5,
            squad: [Class::Standard, Class::Standard, Class::Standard, Class::Heavy, Class::Light],
            circle_radius: 60.0,
            circle_ceiling: map::TREE_MIN,
            capture_time: 20.0,
            decay_time: 100.0,
            win_score: 600.0,
            tower_score: 1.0,
            spire_score: 1.5,
            duration: 600.0,
            jam_radius: 160.0,
            spire_jam_radius: 200.0,
            depot_jam_radius: 120.0,
            outpost_jam_radius: 50.0,
            mesh_range: 70.0,
            mesh_hops: 3,
            link_timeout: 45.0,
            light_battery: 150.0,
            standard_battery: 240.0,
            heavy_battery: 300.0,
            contest_drain: 1.5,
            base_recharge: 10.0,
            depot_recharge: 3.0,
            pad_radius: 60.0,
            respawn_time: 100.0,
            bingo: 60.0,
            ceiling: 100.0,
            tower_vision: 200.0,
            spire_vision: 250.0,
            drone_vision: 150.0,
            base_vision: 150.0,
            layout: map::LayoutKind::Valley,
            place: ground::Place::Valley,
            draw: 0,
            season: ground::Season::Summer,
            scouting: false,
            swap_time: 0.0,
            finite_airframes: false,
            spare_time: 0.0,
            budget: 0.0,
            canopy_range: 0.0,
            relay_range: 0.0,
            df_range: 0.0,
            tag_range: 0.0,
            tags: 0,
            chase_speed: 0.0,
            tag_net: false,
            chase_found: 0.0,
            tagger_cost: 0.0,
            tag_cone: 0.0,
            heavy_cost: 0.0,
            jam_bubble: 0.0,
            jam_found: 0.0,
            jam_drain: 0.0,
            weather: false,
            taskings: false,
            tasking_factor: 0.0,
            fronts: false,
            faults: false,
        }
    }
}

impl Rules {
    /// The rules as they were before v2 (plans/towers-rules-v1.md): one shadow of 140 m for every
    /// tower, one point for every tower, 500 points in 8 minutes, a link lost after 20 s, no
    /// drift, no mesh and no batteries. For measurements to compare with.
    pub fn v1() -> Rules {
        let d = Rules::default();
        Rules {
            jam_radius: 140.0,
            spire_jam_radius: 140.0,
            depot_jam_radius: 140.0,
            spire_vision: d.tower_vision,
            spire_score: 1.0,
            win_score: 500.0,
            duration: 480.0,
            link_timeout: 20.0,
            decay_time: 0.0,
            mesh_range: 0.0,
            mesh_hops: 1,
            ..d.without_batteries()
        }
    }

    /// The v4 rules (plans/towers-rules-v4.md), as far as they are built: the battery swap (and a
    /// slow recharge over the base), finite airframes and a budget for the loadout.
    pub fn v4() -> Rules {
        Rules {
            swap_time: 30.0,
            base_recharge: 4.0,
            finite_airframes: true,
            spare_time: 30.0,
            budget: 20.0,
            canopy_range: 250.0,
            relay_range: 300.0,
            df_range: 400.0,
            tag_range: 8.0,
            tags: 2,
            chase_speed: 20.0,
            jam_bubble: 100.0,
            jam_found: 800.0,
            jam_drain: 0.5,
            weather: true,
            heavy_cost: 6.0,
            taskings: true,
            fronts: true,
            faults: true,
            ..Rules::default()
        }
    }

    /// The same rules with no batteries: for a host that cannot put a drone down.
    pub fn without_batteries(self) -> Rules {
        Rules { light_battery: 0.0, standard_battery: 0.0, heavy_battery: 0.0, ..self }
    }

    /// The class of a team's drone `k`.
    pub fn class(&self, k: usize) -> Class {
        self.squad[k]
    }

    /// The battery of a drone of this class (s of flight); 0 if the drones have none.
    pub fn battery(&self, class: Class) -> f32 {
        match class {
            Class::Light => self.light_battery,
            Class::Standard => self.standard_battery,
            Class::Heavy => self.heavy_battery,
        }
    }

    /// How far a held tower of this kind blocks the enemy's radio (m, across).
    pub fn shadow(&self, kind: Kind) -> f32 {
        match kind {
            Kind::Fort => self.jam_radius,
            Kind::Spire => self.spire_jam_radius,
            Kind::Depot => self.depot_jam_radius,
            Kind::Outpost => self.outpost_jam_radius,
        }
    }

    /// How far a team sees round a tower of this kind that it holds (m, across).
    pub fn vision(&self, kind: Kind) -> f32 {
        match kind {
            Kind::Spire => self.spire_vision,
            _ => self.tower_vision,
        }
    }

    /// The points each second a held tower of this kind gives.
    pub fn points(&self, kind: Kind) -> f32 {
        match kind {
            Kind::Spire => self.spire_score,
            _ => self.tower_score,
        }
    }

    /// Where a team's base is (north, east of the centre).
    pub fn base(&self, team: Team) -> Vec2 {
        match self.place {
            ground::Place::Valley => Vec2::new(-team.sign() * self.base_distance, 0.0),
            ground::Place::Alpine => ground::alpine().draw(self.draw).bases[team.index()],
        }
    }

    /// The rules of a game in the Alpine Valley (expectations/09-towers/alpine/06-scale.expect): a
    /// field 2.4 km across, found by scouting, and a game to match: 15 minutes, 2400 points to win,
    /// and batteries half as long again.
    pub fn alpine() -> Rules {
        let d = Rules::default();
        Rules {
            place: ground::Place::Alpine,
            field_radius: 1200.0,
            scouting: true,
            win_score: 2400.0,
            duration: 900.0,
            light_battery: ALPINE_BATTERIES * d.light_battery,
            standard_battery: ALPINE_BATTERIES * d.standard_battery,
            heavy_battery: ALPINE_BATTERIES * d.heavy_battery,
            ..d
        }
    }

    /// The rules of a game played at `place`, as the programs' `--place` names it: `valley` (the
    /// valley of Towers), `alpine` or `alpine-winter` (the Alpine Valley in summer or in winter, from
    /// draw `draw`).
    pub fn at_place(place: &str, draw: u64) -> Result<Rules, String> {
        let alpine = |season| Rules { season, draw, ..Rules::alpine() };
        match place {
            "valley" => Ok(Rules::default()),
            "alpine" => Ok(alpine(ground::Season::Summer)),
            "alpine-winter" => Ok(alpine(ground::Season::Winter)),
            other => Err(format!("--place {other}: valley, alpine or alpine-winter")),
        }
    }

    /// The place's name, as [`Rules::at_place`] reads it.
    pub fn place_name(&self) -> &'static str {
        match (self.place, self.season) {
            (ground::Place::Valley, _) => "valley",
            (ground::Place::Alpine, ground::Season::Summer) => "alpine",
            (ground::Place::Alpine, ground::Season::Winter) => "alpine-winter",
        }
    }

    /// How much bigger a drone's battery is in this place than in the valley of Towers: the
    /// server's planes and ArduPilot carry that much more too, even with the game's batteries off.
    pub fn battery_scale(&self) -> f32 {
        match self.place {
            ground::Place::Valley => 1.0,
            ground::Place::Alpine => ALPINE_BATTERIES,
        }
    }
}

/// In the Alpine Valley a battery lasts this many times as long.
pub const ALPINE_BATTERIES: f32 = 1.5;

/// Where drone `k` of `team` stands at its base: in a line across the field, 10 m apart, Red's line
/// Blue's turned half round the centre (so that Blue's first drone and Red's first stand on
/// opposite flanks, each as near its own side's depot as the other is to its own).
pub fn base_spot(rules: &Rules, team: Team, k: usize) -> Vec2 {
    rules.base(team) + Vec2::new(0.0, team.sign() * 10.0 * (k as f32 - 2.0))
}

/// What a drone is doing, as far as the referee cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// In the air.
    Flying,
    /// On the ground, its motors running or not.
    Ground,
    /// Crashed: out of the game until it is back at its base.
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drone {
    pub team: Team,
    pub class: Class,
    /// North, east of the centre (m).
    pub at: Vec2,
    /// Height above the field (m).
    pub alt: f32,
    /// North, east (m/s).
    pub vel: Vec2,
    pub phase: Phase,
    /// What it carries besides its camera.
    #[serde(default)]
    pub payload: Payload,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tower {
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    /// North, east of the centre (m).
    pub at: Vec2,
    /// From −1 (Red) to +1 (Blue).
    pub control: f32,
    pub holder: Option<Team>,
    /// Drones of both teams are in its circle.
    pub contested: bool,
}

/// How a game ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Won(Team),
    Draw,
}

/// A tower as a team last saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TowerSighting {
    pub control: f32,
    pub holder: Option<Team>,
    /// The game time it was seen (s).
    pub time: f32,
    /// The team sees it now.
    pub seen: bool,
    /// The team knows where it is: it has seen it, or it is a tower that every team knows of.
    pub found: bool,
}

/// An enemy drone as a team last saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DroneSighting {
    pub at: Vec2,
    pub alt: f32,
    pub vel: Vec2,
    pub phase: Phase,
    /// The game time it was seen (s).
    pub time: f32,
    /// The team sees it now.
    pub seen: bool,
}

/// How a drone is linked to its team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// The team hears from it and can give it orders.
    Up,
    /// It is in the radio shadow of an enemy tower.
    Cut,
    /// It has been out of contact for [`Rules::link_timeout`]: it flies home by itself.
    Lost,
}

/// What a team knows of the field: each tower and each drone of the game (by index), as it last
/// saw them. Its own drones are always seen.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamMap {
    pub towers: Vec<TowerSighting>,
    pub drones: Vec<Option<DroneSighting>>,
    /// The bearings its towers take now (v4).
    pub bearings: Vec<Bearing>,
    /// The team knows where each base is (Blue's, Red's): its own always.
    pub bases_found: [bool; 2],
}

/// Whether a drone sends (v4): a loud drone sends its telemetry and picture, and can be found by
/// direction finding; a quiet one sends nothing, and still hears its orders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Posture {
    #[default]
    Loud,
    Quiet,
    /// Loud, and a drone with a jammer has it on (another drone is only loud).
    Jam,
}

/// A direction from a tower to a loud enemy drone: where it is along a line, not where on it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bearing {
    /// The tower that takes it (its index in the game), and where it stands.
    pub tower: usize,
    pub from: Vec2,
    /// The enemy drone (its index in the game).
    pub drone: usize,
    /// Radians from north, clockwise.
    pub angle: f32,
}

/// A game of Towers.
#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub rules: Rules,
    /// The valley: its lanes, its lake, its clearings and its trees.
    pub map: Map,
    pub towers: Vec<Tower>,
    /// Blue's drones, then Red's.
    pub drones: Vec<Drone>,
    /// Blue's, Red's.
    pub score: [f32; 2],
    /// Since the start (s).
    pub time: f32,
    pub outcome: Option<Outcome>,
    /// Blue's, Red's.
    pub maps: [TeamMap; 2],
    /// What each team's sites saw (its towers and its base, not its drones) of each drone, as it
    /// last saw it: the part of the fog that a ground station cannot build from its drones' reports.
    pub site_drones: [Vec<Option<DroneSighting>>; 2],
    /// Each drone is in the radio shadow of an enemy tower now.
    pub jammed: Vec<bool>,
    /// What each drone has found that its team has not heard yet (scouting): the towers, as it
    /// saw them, and the bases (Blue's, Red's). It tells its team once the team hears it again.
    pub finds: Vec<(Vec<Option<TowerSighting>>, [bool; 2])>,
    /// How long each drone has been out of contact (s); 0 while it is in contact.
    pub silent: Vec<f32>,
    /// What is left of each drone's battery (s), and what its team last heard of it.
    pub battery: Vec<f32>,
    pub reported: Vec<f32>,
    /// How long each drone with an empty battery has been down (s); `None` while it is not.
    pub down_for: Vec<Option<f32>>,
    /// Each team's spare airframes, in the order they take a lost drone's place.
    pub spares: [Vec<Airframe>; 2],
    /// How long each drone has been on the ground at its base (s).
    pub ground_for: Vec<f32>,
    /// Whether each drone sends (v4).
    pub posture: Vec<Posture>,
    /// The tags each drone with a tagger has left (v4).
    pub tags_left: Vec<u32>,
    /// Each drone has shown its payload to the enemy, by using it.
    pub revealed: Vec<bool>,
    /// The weather (v4); the default is clear, as today's game.
    pub weather: Weather,
    /// What higher command orders during the game (events).
    pub taskings: Vec<Tasking>,
    /// The weather fronts of the game (events).
    pub fronts: Vec<Front>,
    /// The fault each drone has now, and when it began (events); what its team last heard of it;
    /// and the faults still to come: (when, drone, fault).
    pub faults: Vec<Option<(FaultKind, f32)>>,
    pub fault_known: Vec<Option<FaultKind>>,
    pub fault_plan: Vec<(f32, usize, FaultKind)>,
}

impl Game {
    /// The start: the layout's towers, each team holding its home tower, and every drone on the
    /// ground at its base.
    pub fn new(rules: Rules) -> Game {
        let map = Map::new(&rules);
        let tower = |name: &str, kind: Kind, at: Vec2, holder: Option<Team>| Tower {
            name: name.to_string(),
            kind,
            at,
            control: holder.map_or(0.0, Team::sign),
            holder,
            contested: false,
        };
        let towers: Vec<Tower> = map.layout.towers.iter().map(|t| tower(&t.name, t.kind, t.at, t.holder)).collect();
        let drones: Vec<Drone> = Team::BOTH
            .into_iter()
            .flat_map(|team| {
                (0..rules.drones).map(move |k| Drone {
                    team,
                    class: rules.class(k),
                    at: base_spot(&rules, team, k),
                    alt: 0.0,
                    vel: Vec2::ZERO,
                    phase: Phase::Ground,
                    payload: Payload::Camera,
                })
            })
            .collect();
        // With scouting, a team knows its own base and its home tower at the start, and nothing
        // else of the field; without, it knows them all.
        let team_map = |team: Team| TeamMap {
            bearings: vec![],
            towers: towers
                .iter()
                .map(|t| TowerSighting {
                    control: t.control,
                    holder: t.holder,
                    time: 0.0,
                    seen: false,
                    found: !rules.scouting || t.holder == Some(team),
                })
                .collect(),
            drones: vec![None; drones.len()],
            bases_found: Team::BOTH.map(|b| !rules.scouting || b == team),
        };
        let maps = Team::BOTH.map(team_map);
        let towers_n = towers.len();
        let n = drones.len();
        let battery: Vec<f32> = drones.iter().map(|d| rules.battery(d.class)).collect();
        Game {
            rules,
            map,
            towers,
            drones,
            score: [0.0; 2],
            time: 0.0,
            outcome: None,
            site_drones: [vec![None; n], vec![None; n]],
            maps,
            jammed: vec![false; n],
            finds: vec![(vec![None; towers_n], [false; 2]); n],
            silent: vec![0.0; n],
            reported: battery.clone(),
            battery,
            down_for: vec![None; n],
            spares: [vec![], vec![]],
            ground_for: vec![0.0; n],
            posture: vec![Posture::Loud; n],
            tags_left: vec![rules.tags; n],
            revealed: vec![false; n],
            weather: Weather::default(),
            taskings: vec![],
            fronts: vec![],
            faults: vec![None; n],
            fault_known: vec![None; n],
            fault_plan: vec![],
        }
    }

    /// The start with each team's loadout (Blue's, Red's): its first airframes fly, the rest are
    /// its spares. A loadout that the rules do not allow is refused.
    pub fn with_loadouts(rules: Rules, loadouts: [&Loadout; 2]) -> Result<Game, String> {
        let mut g = Game::new(rules);
        for team in Team::BOTH {
            let loadout = loadouts[team.index()];
            loadout.check(&rules).map_err(|e| format!("{team:?}'s loadout: {e}"))?;
            for (k, a) in loadout.airframes.iter().take(rules.drones).enumerate() {
                let i = g.drone(team, k);
                (g.drones[i].class, g.drones[i].payload) = (a.class, a.payload);
                g.battery[i] = rules.battery(a.class);
                g.reported[i] = g.battery[i];
            }
            g.spares[team.index()] = loadout.airframes[rules.drones..].to_vec();
        }
        Ok(g)
    }

    /// What is left of drone `i`'s battery (s); `None` if the drones have none.
    pub fn charge(&self, i: usize) -> Option<f32> {
        (self.rules.battery(self.drones[i].class) > 0.0).then_some(self.battery[i])
    }

    /// Every drone's battery full, as the rules have it now.
    pub fn fill_batteries(&mut self) {
        for (b, d) in self.battery.iter_mut().zip(&self.drones) {
            *b = self.rules.battery(d.class);
        }
        self.reported = self.battery.clone();
        self.down_for.fill(None);
    }

    pub fn tower(&self, name: &str) -> usize {
        self.towers.iter().position(|t| t.name == name).unwrap_or_else(|| panic!("no tower {name}"))
    }

    /// The index of a team's `k`th drone.
    pub fn drone(&self, team: Team, k: usize) -> usize {
        team.index() * self.rules.drones + k
    }

    pub fn time_left(&self) -> f32 {
        (self.rules.duration - self.time).max(0.0)
    }

    /// The game goes on by `dt` (s), with the drones where they are now. A game that has ended
    /// does not change.
    pub fn step(&mut self, dt: f32) {
        if self.outcome.is_some() {
            return;
        }
        let dt = dt.min(self.time_left());
        self.time += dt;
        // The faults that are due (events).
        let now = self.time;
        let due: Vec<(f32, usize, FaultKind)> = self.fault_plan.iter().filter(|f| f.0 <= now).copied().collect();
        self.fault_plan.retain(|f| f.0 > now);
        for (_, i, kind) in due {
            if self.drones[i].phase != Phase::Down {
                self.fail(i, kind);
            }
        }
        self.capture(dt);
        self.power(dt);
        self.fight();
        self.jam(dt);
        self.score(dt);
        self.look();
    }

    /// How drone `i` is linked to its team.
    pub fn link(&self, i: usize) -> Link {
        if !self.jammed[i] {
            Link::Up
        } else if link_lost(self.silent[i], self.rules.link_timeout) {
            Link::Lost
        } else {
            Link::Cut
        }
    }

    /// Which drones are out of contact, and for how long. A drone in the radio shadow of a tower
    /// of the enemy is, unless a friend that flies, and is in contact on its own, is within
    /// [`Rules::mesh_range`] of it, or of a chain of such friends at most [`Rules::mesh_hops`] long (a
    /// relayed drone relays for the next). A drone that is down is not.
    fn jam(&mut self, dt: f32) {
        let r = self.rules;
        // A jammer that is on shows what it carries.
        for i in 0..self.drones.len() {
            if self.jams(i) {
                self.revealed[i] = true;
            }
        }
        let shadow: Vec<bool> = self
            .drones
            .iter()
            .map(|d| {
                d.phase != Phase::Down
                    && (self
                        .towers
                        .iter()
                        .any(|t| t.holder == Some(d.team.other()) && t.at.distance(d.at) <= r.shadow(t.kind))
                        || (0..self.drones.len()).any(|j| {
                            // An enemy jammer that is on is a shadow that moves with it.
                            self.jams(j)
                                && self.drones[j].team != d.team
                                && self.drones[j].at.distance(d.at) <= r.jam_bubble
                        }))
            })
            .collect();
        // The canopy (v4): a drone below the treetops is in contact on its own only near a radio of
        // its team, its base or a tower it holds.
        let low = |d: &Drone| d.phase != Phase::Flying || d.alt < r.treetop;
        let near_radio = |d: &Drone| {
            d.at.distance(r.base(d.team)) <= r.canopy_range
                || self.towers.iter().any(|t| t.holder == Some(d.team) && t.at.distance(d.at) <= r.canopy_range)
        };
        let canopy: Vec<bool> = self
            .drones
            .iter()
            .map(|d| r.canopy_range > 0.0 && d.phase != Phase::Down && low(d) && !near_radio(d))
            .collect();
        // How far friend `f` relays drone `i`: a relay its own range; a friend above the trees, a
        // drone that only the canopy cuts, as far as the canopy lets; the mesh otherwise.
        let reach = |f: &Drone, i: usize| {
            let mesh = r.mesh_range;
            let over_trees = if canopy[i] && !shadow[i] && !low(f) { r.canopy_range } else { 0.0 };
            let relay = if f.payload == Payload::Relay { r.relay_range } else { 0.0 };
            mesh.max(over_trees).max(relay)
        };
        // Hop by hop: a drone out of any shadow is in contact on its own (0 hops); each pass lets a
        // drone in a shadow join if a flying friend that joined the pass before is in range.
        let mut hops: Vec<Option<u32>> = shadow.iter().zip(&canopy).map(|(&s, &c)| (!s && !c).then_some(0)).collect();
        for hop in 1..=r.mesh_hops.max(1) {
            let joined: Vec<usize> = (0..self.drones.len())
                .filter(|&i| hops[i].is_none())
                .filter(|&i| {
                    self.drones.iter().enumerate().any(|(j, f)| {
                        f.team == self.drones[i].team
                            && hops[j] == Some(hop - 1)
                            && f.phase == Phase::Flying
                            && f.at.distance(self.drones[i].at) <= reach(f, i)
                    })
                })
                .collect();
            if joined.is_empty() {
                break;
            }
            for i in joined {
                hops[i] = Some(hop);
            }
        }
        for (i, hop) in hops.iter().enumerate() {
            // A link fault cuts the drone off on its own: no friend relays it.
            let jammed = hop.is_none() || self.has_fault(i, FaultKind::Link);
            self.jammed[i] = jammed;
            self.silent[i] = if jammed { self.silent[i] + dt } else { 0.0 };
        }
        // A drone that is quiet goes loud at its bingo battery: its failsafe sends again, so that its
        // commander can bring it home. One that its team hears tells it how much battery it has.
        for i in 0..self.drones.len() {
            if self.posture[i] == Posture::Quiet && self.charge(i).is_some_and(|b| b <= self.rules.bingo) {
                self.posture[i] = Posture::Loud;
            }
            if self.heard(i) {
                self.reported[i] = self.battery[i];
                self.fault_known[i] = self.faults[i].map(|f| f.0);
            }
        }
    }

    /// The batteries: a flying drone uses a second a second, and more for each unit of enemy
    /// weight in its circle; a drone recharges over its base, and in the circle of a depot its
    /// team holds that is not contested. A drone with an empty battery is down, and back at its
    /// base, full, after [`Rules::respawn_time`].
    fn power(&mut self, dt: f32) {
        let r = self.rules;
        for i in 0..self.drones.len() {
            let (d, full) = (self.drones[i], r.battery(self.drones[i].class));
            if full <= 0.0 {
                continue;
            }
            if let Some(down) = self.down_for[i] {
                if !r.finite_airframes && down + dt >= r.respawn_time {
                    self.respawn(i);
                } else if r.finite_airframes && down + dt >= r.spare_time {
                    // The next spare takes its place; with none, its place stays empty.
                    let spares = &mut self.spares[d.team.index()];
                    if !spares.is_empty() {
                        let a = spares.remove(0);
                        (self.drones[i].class, self.drones[i].payload) = (a.class, a.payload);
                        self.respawn(i);
                    }
                } else {
                    self.down_for[i] = Some(down + dt);
                }
                continue;
            }
            if d.phase == Phase::Down {
                continue;
            }
            let flying = d.phase == Phase::Flying;
            let circle = self.towers.iter().find(|t| self.in_circle(&d, t.at));
            let mut change = 0.0;
            if flying {
                let enemy: f32 = circle.map_or(0.0, |t| {
                    self.drones
                        .iter()
                        .filter(|e| e.team != d.team && self.in_circle(e, t.at))
                        .map(|e| e.class.weight())
                        .sum()
                });
                // A tagger that chases (faster than the chase speed) uses twice the battery.
                let chase = r.chase_speed > 0.0 && d.payload == Payload::Tagger && d.vel.length() > r.chase_speed;
                let jam = if self.jams(i) { r.jam_drain } else { 0.0 };
                change -= if chase { 2.0 } else { 1.0 } + jam + r.contest_drain * enemy;
            }
            let at_base = d.at.distance(r.base(d.team)) <= r.pad_radius;
            // The swap: on the ground at its base for the swap time, a drone gets a full battery.
            let swapping = r.swap_time > 0.0 && at_base && d.phase == Phase::Ground;
            self.ground_for[i] = if swapping { self.ground_for[i] + dt } else { 0.0 };
            if swapping {
                if reached(self.ground_for[i], r.swap_time) {
                    self.battery[i] = full;
                    self.faults[i] = None;
                    self.tags_left[i] = r.tags;
                }
                continue;
            }
            if at_base {
                change += r.base_recharge;
            } else if let Some(t) = circle
                && t.kind == Kind::Depot
                && t.holder == Some(d.team)
                && !t.contested
            {
                change += r.depot_recharge;
            }
            self.battery[i] = (self.battery[i] + change * dt).clamp(0.0, full);
            if flying && self.battery[i] <= 0.0 {
                self.drones[i].phase = Phase::Down;
                self.down_for[i] = Some(0.0);
            }
        }
    }

    /// Tags (v4): each drone with a tagger and a tag left takes out the nearest enemy drone within
    /// [`Rules::tag_range`] that it can reach: above the treetops, or over open ground. The tagged
    /// drone is down; the tagger has shown what it carries.
    fn fight(&mut self) {
        let r = self.rules;
        if r.tag_range <= 0.0 {
            return;
        }
        for i in 0..self.drones.len() {
            let t = self.drones[i];
            if t.payload != Payload::Tagger || t.phase != Phase::Flying || self.tags_left[i] == 0 {
                continue;
            }
            let reach = |e: &Drone| (e.at.distance_squared(t.at) + (e.alt - t.alt).powi(2)).sqrt();
            let target = (0..self.drones.len())
                .filter(|&j| {
                    let e = &self.drones[j];
                    e.team != t.team
                        && e.phase == Phase::Flying
                        && reach(e) <= r.tag_range
                        && (e.alt >= r.treetop || self.map.open(e.at))
                        && behind(t.at, e, r.tag_cone)
                })
                .min_by(|&a, &b| reach(&self.drones[a]).total_cmp(&reach(&self.drones[b])));
            if let Some(j) = target {
                // The tagged drone's last picture shows its team the tagger, if its team hears it.
                if self.heard(j) {
                    let s =
                        DroneSighting { at: t.at, alt: t.alt, vel: t.vel, phase: t.phase, time: self.time, seen: true };
                    self.maps[self.drones[j].team.index()].drones[i] = Some(s);
                }
                self.drones[j].phase = Phase::Down;
                self.down_for[j] = Some(0.0);
                self.tags_left[i] -= 1;
                self.revealed[i] = true;
                if r.tag_net {
                    self.drones[i].phase = Phase::Down;
                    self.down_for[i] = Some(0.0);
                }
            }
        }
    }

    /// Drone `i` is on the ground at its base again, with a full battery.
    fn respawn(&mut self, i: usize) {
        let team = self.drones[i].team;
        let k = i % self.rules.drones;
        self.drones[i] = Drone {
            at: base_spot(&self.rules, team, k),
            alt: 0.0,
            vel: Vec2::ZERO,
            phase: Phase::Ground,
            ..self.drones[i]
        };
        self.battery[i] = self.rules.battery(self.drones[i].class);
        self.down_for[i] = None;
        self.tags_left[i] = self.rules.tags;
        self.faults[i] = None;
    }

    /// Is drone `d` in the circle of the tower at `at`? A tagger counts for nothing in a circle.
    fn in_circle(&self, d: &Drone, at: Vec2) -> bool {
        d.phase == Phase::Flying
            && d.payload != Payload::Tagger
            && d.at.distance(at) <= self.rules.circle_radius
            && d.alt < self.rules.circle_ceiling
    }

    fn capture(&mut self, dt: f32) {
        for i in 0..self.towers.len() {
            let at = self.towers[i].at;
            // Drones in the circle, each by its weight.
            let mut count = [0.0f32; 2];
            let mut present = [0usize; 2];
            // A drone with a GPS fault cannot hold an orbit: it counts in no circle.
            for (_, d) in self
                .drones
                .iter()
                .enumerate()
                .filter(|(j, d)| self.in_circle(d, at) && !self.has_fault(*j, FaultKind::Gps))
            {
                count[d.team.index()] += d.class.weight();
                present[d.team.index()] += 1;
            }
            let t = &mut self.towers[i];
            t.contested = present[0] > 0 && present[1] > 0;
            let before = t.control;
            let mut change = (count[0] - count[1]) * dt / self.rules.capture_time;
            // A circle with nobody in it drifts back: towards its holder's end, or towards 0.
            if present == [0, 0] && self.rules.decay_time > 0.0 {
                let end = t.holder.map_or(0.0, Team::sign);
                change = (end - t.control).clamp(-dt / self.rules.decay_time, dt / self.rules.decay_time);
            }
            t.control = (t.control + change).clamp(-1.0, 1.0);
            // The control is summed in floats: an end or the middle within a hair is reached.
            if (1.0 - t.control.abs()) < ENDS {
                t.control = t.control.signum();
            }
            if t.control.abs() < ENDS && before.abs() >= ENDS {
                t.control = 0.0;
            }
            if let Some(h) = t.holder
                && t.control * h.sign() <= 0.0
            {
                t.holder = None;
            }
            if t.control.abs() == 1.0 {
                t.holder = Some(if t.control > 0.0 { Team::Blue } else { Team::Red });
            }
        }
    }

    fn score(&mut self, dt: f32) {
        for team in Team::BOTH {
            let points: f32 = (0..self.towers.len())
                .filter(|&t| self.towers[t].holder == Some(team))
                .map(|t| self.points_now(t))
                .sum();
            let s = &mut self.score[team.index()];
            *s = (*s + points * dt).min(self.rules.win_score);
        }
        let [blue, red] = self.score;
        let win = self.rules.win_score;
        if blue >= win || red >= win || self.time_left() < ENDS {
            self.outcome = Some(if blue > red {
                Outcome::Won(Team::Blue)
            } else if red > blue {
                Outcome::Won(Team::Red)
            } else {
                Outcome::Draw
            });
        }
    }

    /// What `team` can see from: each of its drones that is not down, its base and each tower it
    /// holds, with how far each sees (m, across) and whether it looks from above the trees.
    fn eyes(&self, team: Team) -> Vec<Eye> {
        self.eyes_of(team, true)
    }

    /// The same, with or without the team's drones: its sites alone are its towers and its base.
    fn eyes_of(&self, team: Team, with_drones: bool) -> Vec<Eye> {
        let r = &self.rules;
        // A drone out of contact, or quiet, sends no picture: it sees nothing for its team.
        let drones = (0..self.drones.len())
            .filter(|&i| {
                with_drones && self.drones[i].team == team && self.drones[i].phase != Phase::Down && self.heard(i)
            })
            .map(|i| self.drone_eye(i));
        let towers = self.towers.iter().filter(|t| t.holder == Some(team)).map(|t| Eye {
            at: t.at,
            alt: r.treetop,
            range: r.vision(t.kind),
            high: true,
        });
        let base = Eye { at: r.base(team), alt: 0.0, range: r.base_vision, high: false };
        drones.chain(towers).chain([base]).collect()
    }

    /// What drone `i`'s own camera sees from: where it is, how far, and whether from above the trees.
    fn drone_eye(&self, i: usize) -> Eye {
        let d = &self.drones[i];
        Eye {
            at: d.at,
            alt: d.alt,
            range: self.rules.drone_vision,
            high: d.phase == Phase::Flying && d.alt >= self.rules.treetop,
        }
    }

    /// Scouting: each drone of `team` that its team does not hear keeps what it sees of the towers
    /// and the enemy base; each that it hears tells what it kept.
    fn remember_finds(&mut self, team: Team) {
        let other = team.other();
        for i in (0..self.drones.len()).filter(|&i| self.drones[i].team == team) {
            if self.heard(i) {
                let (towers, bases) =
                    std::mem::replace(&mut self.finds[i], (vec![None; self.towers.len()], [false; 2]));
                let map = &mut self.maps[team.index()];
                for (s, find) in map.towers.iter_mut().zip(towers) {
                    if let Some(f) = find
                        && (!s.found || s.time < f.time)
                    {
                        *s = f;
                    }
                }
                for (found, told) in map.bases_found.iter_mut().zip(bases) {
                    *found |= told;
                }
            } else if self.drones[i].phase != Phase::Down {
                let eye = [self.drone_eye(i)];
                for k in 0..self.towers.len() {
                    let t = &self.towers[k];
                    if self.sees_drone(&eye, t.at, 0.0, false) {
                        let seen = TowerSighting {
                            control: t.control,
                            holder: t.holder,
                            time: self.time,
                            seen: false,
                            found: true,
                        };
                        self.finds[i].0[k] = Some(seen);
                    }
                }
                if self.sees_drone(&eye, self.rules.base(other), 0.0, false) {
                    self.finds[i].1[other.index()] = true;
                }
            }
        }
    }

    /// Does an eye see a drone at `at`, at `alt`? A drone below the treetops is hidden by the
    /// trees from an eye that does not look from above: it is seen only along open ground.
    fn sees_drone(&self, eyes: &[Eye], at: Vec2, alt: f32, flying: bool) -> bool {
        let above = flying && alt >= self.rules.treetop;
        // The weather (v4, and its fronts): nothing sees into or out of the cloud, and no eye sees
        // past the visibility, where it looks from or where the drone is.
        let there = self.weather_at(at);
        if there.cloud_base > 0.0 && alt >= there.cloud_base {
            return false;
        }
        let far = if there.visibility > 0.0 { there.visibility } else { f32::MAX };
        eyes.iter().any(|e| {
            let d = e.at.distance(at);
            d <= self.seen_within(e).min(far)
                && (above || (e.high && d <= self.rules.look_down) || self.map.line_open(e.at, at))
        })
    }

    /// The weather at `p` now: the game's, and that of each front over it, the worse of each.
    pub fn weather_at(&self, p: Vec2) -> Weather {
        let mut w = self.weather;
        for f in self.fronts.iter().filter(|f| self.time >= f.from && self.time < f.until) {
            if f.centre(self.time).distance(p) <= f.radius {
                let worse = |a: f32, b: f32| if a > 0.0 { a.min(b) } else { b };
                w.cloud_base = worse(w.cloud_base, f.cloud_base);
                w.visibility = worse(w.visibility, f.visibility);
            }
        }
        w
    }

    /// How far an eye sees in the weather: nothing from in the cloud, and no farther than the visibility.
    fn seen_within(&self, e: &Eye) -> f32 {
        let w = self.weather_at(e.at);
        if w.cloud_base > 0.0 && e.alt >= w.cloud_base {
            0.0
        } else if w.visibility > 0.0 {
            e.range.min(w.visibility)
        } else {
            e.range
        }
    }

    /// The enemy drones (their numbers in the game) that drone `i` sees with its sensor alone: in
    /// its sensor range, and not hidden by the trees from where it looks. What it reports to its
    /// team, when the team can hear it.
    pub fn drone_senses(&self, i: usize) -> Vec<usize> {
        let d = &self.drones[i];
        if d.phase == Phase::Down {
            return vec![];
        }
        let eye = [Eye {
            at: d.at,
            alt: d.alt,
            range: self.rules.drone_vision,
            high: d.phase == Phase::Flying && d.alt >= self.rules.treetop,
        }];
        (0..self.drones.len())
            .filter(|&j| {
                let e = &self.drones[j];
                e.team != d.team
                    && e.phase != Phase::Down
                    && self.sees_drone(&eye, e.at, e.alt, e.phase == Phase::Flying)
            })
            .collect()
    }

    /// Each team looks round and updates its map.
    pub fn look(&mut self) {
        self.jam(0.0);
        for team in Team::BOTH {
            let eyes = self.eyes(team);
            let reach: Vec<(Vec2, f32)> = eyes.iter().map(|e| (e.at, self.seen_within(e))).collect();
            // A place on the ground among the trees (a tower, a base) is seen as a low drone is.
            let ground_seen: Vec<bool> =
                self.towers.iter().map(|t| self.rules.scouting && self.sees_drone(&eyes, t.at, 0.0, false)).collect();
            let other = team.other();
            let base_seen = self.rules.scouting && self.sees_drone(&eyes, self.rules.base(other), 0.0, false);
            // With scouting, a tower is seen as a place on the ground; without, every tower within
            // an eye's reach is.
            let scouting = self.rules.scouting;
            let sees_tower = |k: usize, at: Vec2| {
                if scouting { ground_seen[k] } else { reach.iter().any(|&(p, r)| p.distance(at) <= r) }
            };
            let time = self.time;
            let seen: Vec<bool> = self
                .drones
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    if d.team == team {
                        // A team hears from its own drones while they are in contact and loud.
                        self.heard(i)
                    } else {
                        d.phase != Phase::Down && self.sees_drone(&eyes, d.at, d.alt, d.phase == Phase::Flying)
                    }
                })
                .collect();
            // Direction finding (v4): a bearing on each loud enemy drone, and two find it.
            let bearings = self.bearings(team);
            let seen: Vec<bool> = seen
                .into_iter()
                .enumerate()
                .map(|(i, s)| {
                    let found = bearings.iter().filter(|b| b.drone == i).count();
                    let loud = self.jams(i) || (self.rules.chase_found > 0.0 && self.chases(i));
                    s || found >= 2 || (found >= 1 && loud)
                })
                .collect();
            // The sites alone (towers and base): what a ground station is told besides its drones' reports.
            let site_eyes = self.eyes_of(team, false);
            let site_seen: Vec<bool> = self
                .drones
                .iter()
                .map(|d| {
                    d.team != team
                        && d.phase != Phase::Down
                        && self.sees_drone(&site_eyes, d.at, d.alt, d.phase == Phase::Flying)
                })
                .collect();
            for ((d, s), seen) in self.drones.iter().zip(self.site_drones[team.index()].iter_mut()).zip(site_seen) {
                if seen {
                    *s = Some(DroneSighting { at: d.at, alt: d.alt, vel: d.vel, phase: d.phase, time, seen: true });
                } else if let Some(s) = s {
                    s.seen = false;
                }
            }
            let map = &mut self.maps[team.index()];
            map.bearings = bearings;
            for ((d, s), seen) in self.drones.iter().zip(map.drones.iter_mut()).zip(seen) {
                if seen {
                    *s = Some(DroneSighting { at: d.at, alt: d.alt, vel: d.vel, phase: d.phase, time, seen: true });
                } else if let Some(s) = s {
                    s.seen = false;
                }
            }
            for (k, (t, s)) in self.towers.iter().zip(map.towers.iter_mut()).enumerate() {
                if sees_tower(k, t.at) {
                    *s = TowerSighting { control: t.control, holder: t.holder, time, seen: true, found: true };
                } else {
                    s.seen = false;
                }
            }
            // The enemy base, once seen, stays on the map.
            if base_seen {
                self.maps[team.index()].bases_found[other.index()] = true;
            }
            if self.rules.scouting {
                self.remember_finds(team);
            }
        }
    }
}

impl Game {
    /// Drone `i` fails now.
    pub fn fail(&mut self, i: usize, kind: FaultKind) {
        self.faults[i] = Some((kind, self.time));
        if kind == FaultKind::Battery {
            let full = self.rules.battery(self.drones[i].class);
            self.battery[i] = (self.battery[i] - 0.3 * full).max(0.0);
        }
    }

    /// Whether drone `i` has this fault now (a link fault lasts [`LINK_FAULT`] s).
    pub fn has_fault(&self, i: usize, kind: FaultKind) -> bool {
        match self.faults[i] {
            Some((FaultKind::Link, since)) => kind == FaultKind::Link && self.time - since < LINK_FAULT,
            Some((k, _)) => k == kind,
            None => false,
        }
    }

    /// What tower `t` scores each second now: its kind's points, times a tasking's factor while
    /// one runs on it.
    pub fn points_now(&self, t: usize) -> f32 {
        let base = self.rules.points(self.towers[t].kind);
        let factor = self
            .taskings
            .iter()
            .filter(|k| k.tower == t && self.time >= k.from && self.time < k.until)
            .map(|k| k.factor)
            .fold(1.0, f32::max);
        base * factor
    }

    /// The taskings both teams have been told of and that have not ended.
    pub fn told_taskings(&self) -> Vec<Tasking> {
        self.taskings.iter().filter(|k| self.time >= k.told && self.time < k.until).copied().collect()
    }

    /// Whether drone `i`'s team hears its telemetry: it is in contact, and loud.
    pub fn heard(&self, i: usize) -> bool {
        !self.jammed[i] && self.posture[i] != Posture::Quiet
    }

    /// Whether drone `i` is a tagger that chases (faster than [`Rules::chase_speed`]).
    pub fn chases(&self, i: usize) -> bool {
        let d = &self.drones[i];
        self.rules.chase_speed > 0.0
            && d.payload == Payload::Tagger
            && d.phase == Phase::Flying
            && d.vel.length() > self.rules.chase_speed
    }

    /// Whether drone `i` has a jammer, flies, and has it on.
    pub fn jams(&self, i: usize) -> bool {
        let d = &self.drones[i];
        self.rules.jam_bubble > 0.0
            && d.payload == Payload::Jammer
            && self.posture[i] == Posture::Jam
            && d.phase == Phase::Flying
    }

    /// The bearings `team`'s towers take now: from each fort or spire it holds, on each loud enemy
    /// drone that flies within [`Rules::df_range`].
    pub fn bearings(&self, team: Team) -> Vec<Bearing> {
        if self.rules.df_range <= 0.0 && self.rules.jam_found <= 0.0 && self.rules.chase_found <= 0.0 {
            return vec![];
        }
        let mut out = vec![];
        for (t, tower) in self.towers.iter().enumerate() {
            if tower.holder != Some(team) || !matches!(tower.kind, Kind::Fort | Kind::Spire) {
                continue;
            }
            for (i, d) in self.drones.iter().enumerate() {
                let loud = self.posture[i] != Posture::Quiet && d.phase == Phase::Flying;
                // A jammer that is on is found from much farther.
                let range = if self.jams(i) {
                    self.rules.jam_found
                } else if self.chases(i) && self.rules.chase_found > 0.0 {
                    self.rules.chase_found.max(self.rules.df_range)
                } else {
                    self.rules.df_range
                };
                if d.team != team && loud && d.at.distance(tower.at) <= range {
                    let to = d.at - tower.at;
                    out.push(Bearing { tower: t, from: tower.at, drone: i, angle: to.y.atan2(to.x) });
                }
            }
        }
        out
    }
}

/// Something a team sees from.
struct Eye {
    at: Vec2,
    /// How high it looks from (m): a tower's top is at the treetops, a base on the ground.
    alt: f32,
    range: f32,
    /// It looks from above the trees (a tower, a drone above the treetops).
    high: bool,
}

/// Whether a drone at `at` is behind `e`: within `cone` degrees of its tail (any place if 0, or if
/// `e` is not moving).
fn behind(at: Vec2, e: &Drone, cone: f32) -> bool {
    if cone <= 0.0 || e.vel.length() < 1.0 {
        return true;
    }
    let (tail, to) = (-e.vel.normalize(), (at - e.at).normalize_or_zero());
    tail.dot(to) >= cone.to_radians().cos()
}

/// How near (in control, or in seconds of the clock) counts as there: the referee sums in floats.
const ENDS: f32 = 1e-4;

/// A drone that has been out of contact for `silent` s has lost its link at `timeout` s. The time is
/// summed in floats, many small steps: a hair under the timeout counts.
pub(crate) fn link_lost(silent: f32, timeout: f32) -> bool {
    reached(silent, timeout)
}

/// Whether a time summed in many small float steps has reached `limit`: a hair under counts.
pub(crate) fn reached(elapsed: f32, limit: f32) -> bool {
    elapsed >= limit * (1.0 - 1e-4)
}

#[cfg(test)]
mod place_tests {
    use super::*;

    #[test]
    fn the_programs_name_the_place_of_a_game_alike() {
        assert_eq!(Rules::at_place("valley", 7), Ok(Rules::default()));
        let alpine = Rules::at_place("alpine", 7).unwrap();
        assert_eq!((alpine.place, alpine.season, alpine.draw), (ground::Place::Alpine, ground::Season::Summer, 7));
        let winter = Rules::at_place("alpine-winter", 7).unwrap();
        assert_eq!((winter.place, winter.season), (ground::Place::Alpine, ground::Season::Winter));
        assert_eq!(winter.place_name(), "alpine-winter");
        assert_eq!(alpine.place_name(), "alpine");
        assert_eq!(Rules::default().place_name(), "valley");
        assert!(Rules::at_place("moon", 1).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.1;

    fn run(g: &mut Game, secs: f32) {
        for _ in 0..(secs / DT).round() as usize {
            g.step(DT);
        }
    }

    fn fly(g: &mut Game, team: Team, k: usize, at: Vec2) {
        let i = g.drone(team, k);
        g.drones[i] = Drone { at, alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
    }

    /// Puts a drone in a circle: flying low, below the treetops, where it counts for the tower.
    fn circle(g: &mut Game, team: Team, k: usize, at: Vec2) {
        let i = g.drone(team, k);
        g.drones[i] = Drone { at, alt: 15.0, phase: Phase::Flying, ..g.drones[i] };
    }

    fn fly_low(g: &mut Game, team: Team, k: usize, at: Vec2) {
        let i = g.drone(team, k);
        g.drones[i] = Drone { at, alt: 12.0, phase: Phase::Flying, ..g.drones[i] };
    }

    /// Only a drone below the treetops takes a tower: one that circles above the trees watches it.
    #[test]
    fn only_a_drone_below_the_treetops_takes_a_tower() {
        let mut g = Game::new(Rules::default());
        let west = g.tower("west");
        let at = g.towers[west].at + Vec2::new(40.0, 0.0);
        fly(&mut g, Team::Blue, 0, at);
        for _ in 0..100 {
            g.step(0.1);
        }
        assert_eq!(g.towers[west].control, 0.0, "a drone 50 m high moved the control");
        fly_low(&mut g, Team::Blue, 0, at);
        for _ in 0..100 {
            g.step(0.1);
        }
        assert!((g.towers[west].control - 0.5).abs() < 0.01, "a low drone moves it 5 % a second");
    }

    #[test]
    fn the_start_has_each_home_tower_held_and_the_rest_neutral() {
        let g = Game::new(Rules { drones: 3, ..Rules::default() });
        let holders: Vec<_> = g.towers.iter().map(|t| t.holder).collect();
        assert_eq!(holders, [Some(Team::Blue), None, None, None, Some(Team::Red)]);
        assert_eq!(g.towers[0].control, 1.0);
        assert!(g.drones.iter().all(|d| d.phase == Phase::Ground));
        assert_eq!(g.drones.iter().filter(|d| d.team == Team::Red).count(), 3);
    }

    #[test]
    fn the_control_moves_by_the_difference_in_drones() {
        let mut g = Game::new(Rules::default());
        let west = g.tower("west");
        let at = g.towers[west].at;
        circle(&mut g, Team::Blue, 0, at + Vec2::new(40.0, 0.0));
        circle(&mut g, Team::Blue, 1, at + Vec2::new(-40.0, 0.0));
        circle(&mut g, Team::Red, 0, at + Vec2::new(0.0, 40.0));
        run(&mut g, 4.0);
        assert!((g.towers[west].control - 0.2).abs() < 1e-3, "{}", g.towers[west].control);
        assert!(g.towers[west].contested);
    }

    #[test]
    fn a_drone_outside_the_circle_or_above_it_does_not_count() {
        let mut g = Game::new(Rules::default());
        let west = g.tower("west");
        let at = g.towers[west].at;
        fly(&mut g, Team::Blue, 0, at + Vec2::new(61.0, 0.0));
        fly(&mut g, Team::Blue, 1, at);
        let i = g.drone(Team::Blue, 1);
        g.drones[i].alt = 121.0;
        run(&mut g, 5.0);
        assert_eq!(g.towers[west].control, 0.0);
    }

    #[test]
    fn the_home_towers_are_forts_the_centre_is_the_spire_and_the_flanks_are_depots() {
        let g = Game::new(Rules::default());
        let kinds: Vec<(&str, Kind)> = g.towers.iter().map(|t| (t.name.as_str(), t.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("Blue home", Kind::Fort),
                ("west", Kind::Depot),
                ("centre", Kind::Spire),
                ("east", Kind::Depot),
                ("Red home", Kind::Fort)
            ]
        );
        let r = g.rules;
        assert_eq!([r.shadow(Kind::Fort), r.shadow(Kind::Spire), r.shadow(Kind::Depot)], [160.0, 200.0, 120.0]);
        assert_eq!([r.points(Kind::Fort), r.points(Kind::Spire), r.points(Kind::Depot)], [1.0, 1.5, 1.0]);
    }

    #[test]
    fn a_team_sees_250_m_round_the_spire_it_holds_and_200_m_round_a_depot() {
        let mut g = Game::new(Rules::default());
        let (centre, west) = (g.tower("centre"), g.tower("west"));
        let red = g.drone(Team::Red, 0);
        // A Red drone above the trees, 240 m from the one tower that Blue holds.
        for (tower, seen) in [(centre, true), (west, false)] {
            for t in [centre, west] {
                g.towers[t].holder = (t == tower).then_some(Team::Blue);
            }
            g.drones[red] = Drone {
                at: g.towers[tower].at + Vec2::new(0.0, 240.0),
                alt: 60.0,
                phase: Phase::Flying,
                ..g.drones[red]
            };
            g.maps = Game::new(Rules::default()).maps;
            g.look();
            let s = g.maps[Team::Blue.index()].drones[red].map(|s| s.seen);
            assert_eq!(s.unwrap_or(false), seen, "{}", g.towers[tower].name);
        }
    }

    /// A game with the batteries on (150, 240 and 300 s), Blue's first drone (a standard one)
    /// flying at `at`, with `left` s in its battery.
    fn charged(at: Vec2, left: f32) -> (Game, usize) {
        let rules = Rules { light_battery: 150.0, standard_battery: 240.0, heavy_battery: 300.0, ..Rules::default() };
        let mut g = Game::new(rules);
        circle(&mut g, Team::Blue, 0, at);
        let i = g.drone(Team::Blue, 0);
        g.battery[i] = left;
        g.look();
        (g, i)
    }

    const MID: Vec2 = Vec2::new(-220.0, 0.0);

    #[test]
    fn a_game_with_no_batteries_never_runs_one_down() {
        let mut g = Game::new(Rules::default().without_batteries());
        fly(&mut g, Team::Blue, 0, MID);
        run(&mut g, 600.0);
        let i = g.drone(Team::Blue, 0);
        assert_eq!((g.drones[i].phase, g.battery[i]), (Phase::Flying, 0.0));
    }

    #[test]
    fn a_flying_drone_uses_a_second_of_battery_each_second_and_a_drone_on_the_ground_none() {
        let (mut g, i) = charged(MID, 100.0);
        run(&mut g, 10.0);
        assert!((g.battery[i] - 90.0).abs() < 0.01, "{}", g.battery[i]);
        let j = g.drone(Team::Blue, 1);
        g.battery[j] = 100.0;
        // On the ground, away from the base's pad.
        g.drones[j].at = Vec2::new(-100.0, 0.0);
        run(&mut g, 10.0);
        assert!((g.battery[j] - 100.0).abs() < 0.01, "{}", g.battery[j]);
    }

    #[test]
    fn a_drone_recharges_10_s_each_second_over_its_base_and_never_over_the_full_battery() {
        let (mut g, i) = charged(Vec2::new(-520.0, 0.0), 100.0);
        run(&mut g, 10.0);
        assert!((g.battery[i] - 190.0).abs() < 0.01, "flying uses 1: {}", g.battery[i]);
        run(&mut g, 10.0);
        assert_eq!(g.battery[i], 240.0, "the most a standard drone holds");
    }

    #[test]
    fn enemy_weight_in_the_circle_makes_a_drone_use_more() {
        // Enemy classes: standard 1, heavy 2, light 0.5. Red drone 0 is standard, 3 heavy, 4 light.
        for (k, per_second) in [(0, 2.5), (3, 4.0), (4, 1.75)] {
            let (mut g, i) = charged(Vec2::ZERO + Vec2::new(40.0, 0.0), 100.0);
            circle(&mut g, Team::Red, k, Vec2::new(-40.0, 0.0));
            run(&mut g, 10.0);
            assert!((g.battery[i] - (100.0 - 10.0 * per_second)).abs() < 0.01, "enemy {k}: {}", g.battery[i]);
        }
    }

    #[test]
    fn a_depot_the_team_holds_recharges_unless_the_circle_is_contested_and_a_fort_never_does() {
        let west_at = Game::new(Rules::default()).towers[1].at;
        let (mut g, i) = charged(west_at + Vec2::new(40.0, 0.0), 100.0);
        let west = g.tower("west");
        g.towers[west].holder = Some(Team::Blue);
        g.towers[west].control = 1.0;
        run(&mut g, 10.0);
        assert!((g.battery[i] - 120.0).abs() < 0.01, "+3 -1: {}", g.battery[i]);
        // An enemy in the circle: contested, no recharge, and the drain is higher.
        circle(&mut g, Team::Red, 0, west_at);
        g.battery[i] = 100.0;
        run(&mut g, 10.0);
        assert!((g.battery[i] - 75.0).abs() < 0.01, "{}", g.battery[i]);
        // A depot the enemy holds, a fort the team holds.
        let (mut g, i) = charged(g.towers[g.tower("Blue home")].at + Vec2::new(40.0, 0.0), 100.0);
        run(&mut g, 10.0);
        assert!((g.battery[i] - 90.0).abs() < 0.01, "a fort: {}", g.battery[i]);
    }

    #[test]
    fn a_drone_with_an_empty_battery_is_down_and_is_back_full_at_its_base_after_the_respawn_time() {
        let (mut g, i) = charged(MID, 5.0);
        run(&mut g, 5.5);
        assert_eq!(g.drones[i].phase, Phase::Down);
        run(&mut g, 99.0);
        assert_eq!(g.drones[i].phase, Phase::Down, "100 s from the empty battery");
        run(&mut g, 2.0);
        let d = g.drones[i];
        assert_eq!(d.phase, Phase::Ground);
        assert_eq!(d.alt, 0.0);
        assert!(d.at.distance(g.rules.base(Team::Blue)) < 30.0, "{:?}", d.at);
        assert_eq!(g.battery[i], 240.0);
    }

    /// A game by the v4 rules, with Blue's first drone at `at` (on the ground if `alt` is None).
    fn v4_with(at: Vec2, alt: Option<f32>, battery: f32) -> (Game, usize) {
        let mut g = Game::new(Rules::v4());
        let i = g.drone(Team::Blue, 0);
        g.drones[i] = Drone {
            at,
            alt: alt.unwrap_or(0.0),
            phase: if alt.is_some() { Phase::Flying } else { Phase::Ground },
            ..g.drones[i]
        };
        g.battery[i] = battery;
        (g, i)
    }

    #[test]
    fn the_v4_rules_swap_in_30_s_recharge_at_4_over_the_base_and_lose_airframes_from_a_budget_of_20() {
        let r = Rules::v4();
        assert_eq!(
            (r.swap_time, r.base_recharge, r.finite_airframes, r.spare_time, r.budget),
            (30.0, 4.0, true, 30.0, 20.0)
        );
        let d = Rules::default();
        assert_eq!((d.swap_time, d.finite_airframes, d.budget), (0.0, false, 0.0), "today's game has none of it");
    }

    #[test]
    fn a_drone_on_the_ground_at_its_base_for_the_swap_time_gets_a_full_battery_and_not_before() {
        let base = Rules::v4().base(Team::Blue);
        let (mut g, i) = v4_with(base, None, 50.0);
        run(&mut g, 20.0);
        assert_eq!(g.battery[i], 50.0, "no swap yet, and no slow recharge on the ground");
        run(&mut g, 10.0);
        assert_eq!(g.battery[i], 240.0);
    }

    #[test]
    fn the_swap_starts_again_when_the_drone_leaves_the_ground() {
        let base = Rules::v4().base(Team::Blue);
        let (mut g, i) = v4_with(base, None, 50.0);
        run(&mut g, 20.0);
        g.drones[i].phase = Phase::Flying;
        g.drones[i].alt = 20.0;
        run(&mut g, 1.0);
        g.drones[i].phase = Phase::Ground;
        g.drones[i].alt = 0.0;
        run(&mut g, 20.0);
        assert!(g.battery[i] < 240.0, "20 s and 20 s are not one swap: {}", g.battery[i]);
    }

    #[test]
    fn a_drone_circling_over_its_base_recharges_slowly_with_the_swap_on() {
        let base = Rules::v4().base(Team::Blue);
        let (mut g, i) = v4_with(base, Some(50.0), 100.0);
        run(&mut g, 10.0);
        assert!((g.battery[i] - 130.0).abs() < 0.01, "4 a second less 1 a second of flight: {}", g.battery[i]);
    }

    /// A game by the v4 rules with Blue's first drone at `at`, `alt` high, and the rest at their bases.
    fn canopy(at: Vec2, alt: f32) -> (Game, usize) {
        let mut g = Game::new(Rules::v4());
        let i = g.drone(Team::Blue, 0);
        g.drones[i] = Drone { at, alt, phase: Phase::Flying, ..g.drones[i] };
        g.look();
        (g, i)
    }

    #[test]
    fn the_v4_rules_have_a_canopy_of_250_m_and_a_relay_of_300_m() {
        assert_eq!((Rules::v4().canopy_range, Rules::v4().relay_range), (250.0, 300.0));
        assert_eq!((Rules::default().canopy_range, Rules::default().relay_range), (0.0, 0.0));
    }

    #[test]
    fn a_low_drone_far_from_any_radio_of_its_team_is_cut_and_a_high_one_is_not() {
        let west = Game::new(Rules::v4()).towers[1].at;
        let (g, i) = canopy(west, 17.0);
        assert!(g.jammed[i], "low, {} m from the base", west.distance(g.rules.base(Team::Blue)));
        let (g, i) = canopy(west, 50.0);
        assert!(!g.jammed[i], "high");
        let (mut g, i) = canopy(west, 17.0);
        g.rules.canopy_range = 0.0;
        g.look();
        assert!(!g.jammed[i], "with no canopy");
    }

    #[test]
    fn a_held_tower_and_the_base_are_radios_for_a_low_drone_within_the_canopy_range() {
        let (mut g, i) = canopy(Game::new(Rules::v4()).towers[1].at + Vec2::new(0.0, 240.0), 17.0);
        assert!(g.jammed[i]);
        g.towers[1].holder = Some(Team::Blue);
        g.look();
        assert!(!g.jammed[i], "240 m from a tower Blue holds");
        g.towers[1].holder = Some(Team::Red);
        g.look();
        assert!(g.jammed[i], "a tower Red holds is no radio of Blue's");
        let base = g.rules.base(Team::Blue);
        let (g, i) = canopy(base + Vec2::new(240.0, 0.0), 17.0);
        assert!(!g.jammed[i], "240 m from its base");
    }

    #[test]
    fn a_high_friend_in_contact_relays_a_low_drone_within_the_canopy_range_and_a_low_one_only_the_mesh() {
        let west = Game::new(Rules::v4()).towers[1].at;
        let (mut g, i) = canopy(west, 17.0);
        let j = g.drone(Team::Blue, 1);
        g.drones[j] = Drone { at: west + Vec2::new(0.0, 200.0), alt: 50.0, phase: Phase::Flying, ..g.drones[j] };
        g.look();
        assert!(!g.jammed[i], "a high friend 200 m away");
        g.drones[j].alt = 17.0;
        g.drones[j].at = west + Vec2::new(0.0, 60.0);
        g.look();
        assert!(g.jammed[i] && g.jammed[j], "a low friend that is cut itself relays nothing");
    }

    #[test]
    fn a_relay_carries_the_radio_300_m_into_a_shadow() {
        let mut g = Game::new(Rules::v4());
        let red = g.towers[4].at;
        let (i, j) = (g.drone(Team::Blue, 0), g.drone(Team::Blue, 1));
        g.drones[i] = Drone { at: red + Vec2::new(-100.0, 0.0), alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
        g.drones[j] = Drone { at: red + Vec2::new(-380.0, 0.0), alt: 50.0, phase: Phase::Flying, ..g.drones[j] };
        g.look();
        assert!(g.jammed[i], "a friend 280 m away is no relay");
        g.drones[j].payload = Payload::Relay;
        g.look();
        assert!(!g.jammed[i], "a relay 280 m away is");
    }

    #[test]
    fn a_quiet_drone_is_in_contact_but_its_team_neither_hears_it_nor_sees_through_it() {
        let mut g = Game::new(Rules::v4());
        let (i, scout) = (g.drone(Team::Blue, 0), g.drone(Team::Red, 0));
        g.drones[i] = Drone { at: Vec2::new(-100.0, 0.0), alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
        g.step(0.1);
        g.posture[i] = Posture::Quiet;
        g.step(0.1);
        g.drones[i].at = Vec2::new(0.0, 0.0);
        g.drones[scout] = Drone { at: Vec2::new(50.0, 0.0), alt: 50.0, phase: Phase::Flying, ..g.drones[scout] };
        g.step(0.1);
        assert!(!g.jammed[i], "it hears its orders");
        let own = g.maps[0].drones[i].unwrap();
        assert!(!own.seen && own.at != Vec2::ZERO, "its team has where it last heard from it: {own:?}");
        assert!(g.maps[0].drones[scout].is_none_or(|s| !s.seen), "its camera adds nothing to the map");
        let v = g.view(Team::Blue);
        assert!(v.drones[0].linked && !v.drones[0].heard && v.drones[0].at != Vec2::ZERO);
        g.posture[i] = Posture::Loud;
        g.step(0.1);
        assert!(g.maps[0].drones[i].unwrap().seen && g.maps[0].drones[scout].unwrap().seen);
    }

    #[test]
    fn a_quiet_drone_reports_no_battery_and_goes_loud_at_its_bingo() {
        let (mut g, i) = canopy(Vec2::new(-200.0, 0.0), 50.0);
        g.battery[i] = 100.0;
        g.reported[i] = 100.0;
        g.posture[i] = Posture::Quiet;
        run(&mut g, 10.0);
        assert_eq!(g.reported[i], 100.0, "it sent nothing");
        run(&mut g, 31.0);
        assert_eq!(g.posture[i], Posture::Loud, "at {} s it goes loud", g.battery[i]);
        assert!((g.reported[i] - g.battery[i]).abs() < 1e-3, "and reports again");
    }

    /// Blue's first drone, a tagger, high at `at`; the Red scout at `at + off`, `alt` high.
    fn duel(at: Vec2, off: Vec2, alt: f32) -> (Game, usize, usize) {
        let mut g = Game::new(Rules::v4());
        let (i, j) = (g.drone(Team::Blue, 0), g.drone(Team::Red, 0));
        g.drones[i] = Drone { at, alt: 24.0, phase: Phase::Flying, payload: Payload::Tagger, ..g.drones[i] };
        g.drones[j] = Drone { at: at + off, alt, phase: Phase::Flying, ..g.drones[j] };
        (g, i, j)
    }

    #[test]
    fn the_v4_rules_tag_at_8_m_with_two_tags() {
        assert_eq!((Rules::v4().tag_range, Rules::v4().tags), (8.0, 2));
        assert_eq!(Rules::default().tag_range, 0.0);
    }

    #[test]
    fn a_tagger_takes_out_an_enemy_within_range_above_the_trees_and_shows_what_it_is() {
        let (mut g, i, j) = duel(Vec2::new(-200.0, 0.0), Vec2::new(5.0, 0.0), 28.0);
        g.step(0.1);
        assert_eq!(g.drones[j].phase, Phase::Down);
        assert_eq!(g.tags_left[i], 1);
        let v = g.view(Team::Red);
        let me = v.enemies.iter().find(|e| e.k == 0).expect("Red saw it");
        assert_eq!((me.class, me.payload), (Some(Class::Standard), Some(Payload::Tagger)));
        let (mut far, _, j) = duel(Vec2::new(-200.0, 0.0), Vec2::new(9.0, 0.0), 24.0);
        far.step(0.1);
        assert_eq!(far.drones[j].phase, Phase::Flying, "9 m is too far");
        let (mut empty, i, j) = duel(Vec2::new(-200.0, 0.0), Vec2::new(5.0, 0.0), 24.0);
        empty.tags_left[i] = 0;
        empty.step(0.1);
        assert_eq!(empty.drones[j].phase, Phase::Flying, "no tags left");
        assert!(empty.view(Team::Red).enemies.iter().all(|e| e.payload.is_none()), "it has not shown it");
    }

    #[test]
    fn a_low_drone_is_safe_from_tags_under_the_trees_but_not_over_open_ground() {
        let g = Game::new(Rules::v4());
        let forest = (0..400).map(|k| Vec2::new(-300.0, -200.0 + k as f32)).find(|&p| !g.map.open(p)).unwrap();
        let (mut under, _, j) = duel(forest, Vec2::ZERO, 17.0);
        under.step(0.1);
        assert_eq!(under.drones[j].phase, Phase::Flying, "under the trees");
        let lane = g.map.lanes[0].at(150.0);
        assert!(g.map.open(lane));
        let (mut open, _, j) = duel(lane, Vec2::ZERO, 17.0);
        open.step(0.1);
        assert_eq!(open.drones[j].phase, Phase::Down, "low over a lane");
    }

    #[test]
    fn a_tagger_counts_for_nothing_in_a_circle_and_a_swap_rearms_it() {
        let mut g = Game::new(Rules::v4());
        let i = g.drone(Team::Blue, 0);
        let west = g.towers[1].at;
        g.drones[i] = Drone {
            at: west + Vec2::new(30.0, 0.0),
            alt: 17.0,
            phase: Phase::Flying,
            payload: Payload::Tagger,
            ..g.drones[i]
        };
        run(&mut g, 10.0);
        assert_eq!((g.towers[1].control, g.towers[1].contested), (0.0, false));
        let base = g.rules.base(Team::Blue);
        g.drones[i] = Drone { at: base, alt: 0.0, phase: Phase::Ground, ..g.drones[i] };
        g.tags_left[i] = 0;
        run(&mut g, 30.0);
        assert_eq!(g.tags_left[i], 2);
    }

    #[test]
    fn a_tagger_faster_than_the_chase_speed_uses_twice_the_battery() {
        assert_eq!(Rules::v4().chase_speed, 20.0);
        let (mut g, i, _) = duel(Vec2::new(-200.0, 0.0), Vec2::new(300.0, 0.0), 50.0);
        g.battery[i] = 100.0;
        g.drones[i].vel = Vec2::new(22.0, 0.0);
        run(&mut g, 10.0);
        assert!((g.battery[i] - 80.0).abs() < 0.01, "{}", g.battery[i]);
        g.drones[i].vel = Vec2::new(16.0, 0.0);
        run(&mut g, 10.0);
        assert!((g.battery[i] - 70.0).abs() < 0.01, "cruising: {}", g.battery[i]);
    }

    /// The Red scout with a jammer, `posture`, 50 m from Blue's first drone high at (-200, 0).
    fn jamming(posture: Posture, payload: Payload) -> (Game, usize, usize) {
        let mut g = Game::new(Rules::v4());
        let (i, j) = (g.drone(Team::Blue, 0), g.drone(Team::Red, 0));
        g.drones[i] = Drone { at: Vec2::new(-200.0, 0.0), alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
        g.drones[j] = Drone { at: Vec2::new(-150.0, 0.0), alt: 50.0, phase: Phase::Flying, payload, ..g.drones[j] };
        g.posture[j] = posture;
        g.look();
        (g, i, j)
    }

    #[test]
    fn the_v4_rules_jam_100_m_are_found_from_800_m_and_use_half_again_the_battery() {
        let r = Rules::v4();
        assert_eq!((r.jam_bubble, r.jam_found, r.jam_drain), (100.0, 800.0, 0.5));
    }

    #[test]
    fn a_jammer_that_is_on_cuts_the_enemy_near_it_and_is_heard_by_its_own_team() {
        let (g, i, j) = jamming(Posture::Jam, Payload::Jammer);
        assert!(g.jammed[i], "the Blue drone 50 m away is cut");
        assert!(g.heard(j), "a jamming drone is loud");
        let (g, i, _) = jamming(Posture::Loud, Payload::Jammer);
        assert!(!g.jammed[i], "a jammer that is off");
        let (g, i, _) = jamming(Posture::Jam, Payload::Camera);
        assert!(!g.jammed[i], "no jammer to switch on");
    }

    #[test]
    fn one_tower_finds_a_jammer_that_is_on_from_800_m_and_it_shows_what_it_carries() {
        let (mut g, _, j) = jamming(Posture::Jam, Payload::Jammer);
        g.rules.df_range = 0.0;
        let home = g.towers[0].at;
        g.drones[j].at = home + Vec2::new(0.0, 700.0);
        g.look();
        let s = g.maps[0].drones[j].expect("found by the Blue home tower alone");
        assert!(s.seen);
        assert_eq!(g.view(Team::Blue).enemies.iter().find(|e| e.k == 0).and_then(|e| e.payload), Some(Payload::Jammer));
    }

    #[test]
    fn a_jammer_that_is_on_uses_half_again_the_battery() {
        let (mut g, _, j) = jamming(Posture::Jam, Payload::Jammer);
        g.battery[j] = 100.0;
        run(&mut g, 10.0);
        assert!((g.battery[j] - 85.0).abs() < 0.01, "{}", g.battery[j]);
    }

    /// Blue sees the Red scout high, 100 m from the Blue home tower, in `weather`?
    fn sees_scout(weather: Weather, alt: f32) -> bool {
        let mut g = Game::new(Rules::v4());
        g.weather = weather;
        let j = g.drone(Team::Red, 0);
        g.drones[j] = Drone { at: g.towers[0].at + Vec2::new(0.0, 100.0), alt, phase: Phase::Flying, ..g.drones[j] };
        g.look();
        g.maps[0].drones[j].is_some_and(|s| s.seen)
    }

    #[test]
    fn a_drone_in_the_cloud_is_unseen_and_poor_visibility_shortens_every_eye() {
        assert!(sees_scout(Weather::default(), 50.0), "a clear day");
        assert!(!sees_scout(Weather { cloud_base: 40.0, ..Weather::default() }, 50.0), "in the cloud");
        assert!(sees_scout(Weather { cloud_base: 60.0, ..Weather::default() }, 50.0), "under the cloud");
        assert!(!sees_scout(Weather { visibility: 80.0, ..Weather::default() }, 50.0), "100 m in 80 m of visibility");
        assert!(sees_scout(Weather { visibility: 120.0, ..Weather::default() }, 50.0));
    }

    #[test]
    fn a_drone_in_the_cloud_sees_nothing() {
        let mut g = Game::new(Rules::v4());
        g.weather.cloud_base = 40.0;
        let (i, j) = (g.drone(Team::Blue, 0), g.drone(Team::Red, 0));
        g.drones[i] = Drone { at: Vec2::new(0.0, 0.0), alt: 50.0, phase: Phase::Flying, ..g.drones[i] };
        g.drones[j] = Drone { at: Vec2::new(60.0, 0.0), alt: 30.0, phase: Phase::Flying, ..g.drones[j] };
        g.look();
        assert!(g.maps[0].drones[j].is_none_or(|s| !s.seen), "Blue's eye is in the cloud");
        assert!(g.drone_senses(i).is_empty());
    }

    #[test]
    fn with_a_net_the_tagger_goes_down_with_its_quarry() {
        let (mut g, i, j) = duel(Vec2::new(-200.0, 0.0), Vec2::new(5.0, 0.0), 28.0);
        g.rules.tag_net = true;
        g.step(0.1);
        assert_eq!((g.drones[i].phase, g.drones[j].phase), (Phase::Down, Phase::Down));
    }

    #[test]
    fn a_chasing_tagger_is_found_by_one_tower_when_the_rule_says_so() {
        let (mut g, i, _) = duel(Vec2::new(-200.0, 0.0), Vec2::new(300.0, 0.0), 50.0);
        g.drones[i].vel = Vec2::new(22.0, 0.0);
        g.rules.df_range = 0.0;
        (g.towers[4].holder, g.towers[4].control) = (Some(Team::Red), -1.0);
        g.drones[i].at = g.towers[4].at + Vec2::new(0.0, -700.0);
        g.look();
        assert!(g.maps[1].drones[i].is_none_or(|s| !s.seen), "not found without the rule");
        g.rules.chase_found = 800.0;
        g.look();
        assert!(g.maps[1].drones[i].is_some_and(|s| s.seen), "found by one tower while it chases");
        g.drones[i].vel = Vec2::new(16.0, 0.0);
        g.maps[1].drones[i] = None;
        g.look();
        assert!(g.maps[1].drones[i].is_none(), "not while it cruises");
    }

    #[test]
    fn a_heavy_drone_can_cost_more() {
        let r = Rules::v4();
        assert_eq!(r.heavy_cost, 6.0, "the v4 price: a weight of 2 for twice a standard drone");
        assert_eq!(Airframe::plain(Class::Heavy).cost_in(&r), 6.0);
        assert_eq!(Airframe::new(Class::Heavy, Payload::Jammer).cost_in(&r), 8.0);
        assert_eq!(Airframe::plain(Class::Heavy).cost_in(&Rules::default()), 4.0, "today's price");
    }

    #[test]
    fn a_tagger_can_cost_more() {
        let r = Rules { tagger_cost: 3.0, ..Rules::v4() };
        let a = Airframe::new(Class::Light, Payload::Tagger);
        assert_eq!((a.cost(), a.cost_in(&r)), (3.0, 5.0));
        let mut l = Loadout::squad(&r);
        l.airframes[4] = a;
        l.airframes.push(Airframe::plain(Class::Light));
        assert!(l.check(&Rules::v4()).is_ok() && l.check(&r).is_err(), "20 at the price of 1, 22 at 3");
    }

    #[test]
    fn with_a_cone_a_tag_is_only_from_behind() {
        // The quarry flies east; the tagger 5 m behind it (west), or 5 m ahead of it (east).
        let tag = |off: Vec2| {
            let (mut g, _, j) = duel(Vec2::new(-200.0, 0.0), off, 24.0);
            g.rules.tag_cone = 60.0;
            g.drones[j].vel = Vec2::new(0.0, 16.0);
            g.step(0.1);
            g.drones[j].phase == Phase::Down
        };
        assert!(tag(Vec2::new(0.0, 5.0)), "from behind");
        assert!(!tag(Vec2::new(0.0, -5.0)), "head on");
        assert!(!tag(Vec2::new(5.0, 0.0)), "from the side");
    }

    #[test]
    fn a_tasking_triples_a_towers_points_while_it_runs_and_is_told_a_minute_before() {
        assert!(Rules::v4().taskings && !Rules::default().taskings);
        let mut g = Game::new(Rules::v4());
        (g.towers[1].holder, g.towers[1].control) = (Some(Team::Blue), 1.0);
        g.taskings = vec![Tasking::at(1, 100.0)];
        g.time = 30.0;
        assert!(g.view(Team::Blue).taskings.is_empty(), "70 s before it starts");
        g.time = 50.0;
        assert_eq!(g.view(Team::Red).taskings.len(), 1, "50 s before: told to both teams");
        g.time = 100.0;
        let before = g.score[0];
        run(&mut g, 10.0);
        assert!((g.score[0] - before - 40.0).abs() < 0.01, "home 10 and the west tower 30: {}", g.score[0] - before);
        g.time = 220.0;
        let before = g.score[0];
        run(&mut g, 10.0);
        assert!((g.score[0] - before - 20.0).abs() < 0.01, "over: {}", g.score[0] - before);
        assert!(g.view(Team::Blue).taskings.is_empty(), "an ended tasking is not shown");
    }

    #[test]
    fn a_front_hides_what_is_in_its_cloud_while_it_lasts_and_drifts_with_the_wind() {
        assert!(Rules::v4().fronts && !Rules::default().fronts);
        let mut g = Game::new(Rules::v4());
        let home = g.towers[0].at;
        let scout = g.drone(Team::Red, 0);
        g.drones[scout] =
            Drone { at: home + Vec2::new(0.0, 100.0), alt: 50.0, phase: Phase::Flying, ..g.drones[scout] };
        g.fronts = vec![Front::over(home, 10.0, 100.0)];
        g.look();
        assert!(g.maps[0].drones[scout].is_some_and(|s| s.seen), "before it comes");
        g.time = 20.0;
        g.maps[0].drones[scout] = None;
        g.look();
        assert!(g.maps[0].drones[scout].is_none(), "under its cloud");
        g.drones[scout].alt = 30.0;
        g.drones[scout].at = home + Vec2::new(0.0, 150.0);
        g.look();
        assert!(g.maps[0].drones[scout].is_none(), "below the cloud, but 150 m in 100 m of visibility");
        g.time = 120.0;
        g.look();
        assert!(g.maps[0].drones[scout].is_some_and(|s| s.seen), "after it has gone");
        let f = Front { drift: Vec2::new(0.0, 5.0), ..Front::over(home, 10.0, 100.0) };
        assert_eq!(f.centre(30.0), home + Vec2::new(0.0, 100.0));
        assert_eq!(g.view(Team::Red).fronts.len(), 1, "both teams are told the forecast");
        g.fronts[0].told_from = 40.0;
        assert_eq!(g.view(Team::Blue).fronts[0].from, 40.0, "the forecast, not the truth");
    }

    #[test]
    fn faults_come_when_planned_do_what_they_say_are_heard_and_are_repaired_at_a_swap() {
        assert!(Rules::v4().faults && !Rules::default().faults);
        let west = Game::new(Rules::v4()).towers[1].at;
        let (mut g, i) = canopy(west + Vec2::new(30.0, 0.0), 17.0);
        (g.towers[1].holder, g.towers[1].control) = (Some(Team::Blue), 1.0);
        g.battery[i] = 200.0;
        g.fault_plan = vec![(5.0, i, FaultKind::Battery)];
        run(&mut g, 4.0);
        assert!(g.faults[i].is_none());
        run(&mut g, 2.0);
        // 72 s gone at once; the depot Blue holds gives 2 s a second net for the 6 s.
        assert!((g.battery[i] - (200.0 - 72.0 + 12.0)).abs() < 1.0, "{}", g.battery[i]);
        assert_eq!(g.view(Team::Blue).drones[0].fault, Some(FaultKind::Battery), "heard");
        // GPS: it counts in no circle.
        (g.towers[1].holder, g.towers[1].control) = (None, 0.0);
        g.fail(i, FaultKind::Gps);
        run(&mut g, 10.0);
        assert_eq!(g.towers[1].control, 0.0);
        // Link: cut for 30 s, then back.
        g.fail(i, FaultKind::Link);
        g.look();
        assert!(g.jammed[i]);
        run(&mut g, 31.0);
        assert!(!g.jammed[i]);
        // A swap repairs it.
        let base = g.rules.base(Team::Blue);
        g.fail(i, FaultKind::Gps);
        g.drones[i] = Drone { at: base, alt: 0.0, phase: Phase::Ground, ..g.drones[i] };
        run(&mut g, 30.0);
        assert!(g.faults[i].is_none());
    }

    #[test]
    fn a_quiet_drone_does_not_tell_its_fault() {
        let (mut g, i) = canopy(Vec2::new(-200.0, 0.0), 50.0);
        g.posture[i] = Posture::Quiet;
        g.fail(i, FaultKind::Gps);
        g.step(0.1);
        assert_eq!(g.view(Team::Blue).drones[0].fault, None);
    }

    #[test]
    fn a_tagged_drone_is_a_lost_airframe() {
        let (mut g, _, j) = duel(Vec2::new(-200.0, 0.0), Vec2::new(5.0, 0.0), 28.0);
        g.spares[1] = vec![Airframe::plain(Class::Heavy)];
        run(&mut g, 31.0);
        assert_eq!((g.drones[j].phase, g.drones[j].class), (Phase::Ground, Class::Heavy), "the spare");
    }

    /// The Red scout high at `at`, Blue holding the centre if `centre`.
    fn found(at: Vec2, centre: bool, posture: Posture) -> Game {
        let mut g = Game::new(Rules::v4());
        let scout = g.drone(Team::Red, 0);
        g.drones[scout] = Drone { at, alt: 50.0, phase: Phase::Flying, ..g.drones[scout] };
        g.posture[scout] = posture;
        if centre {
            (g.towers[2].holder, g.towers[2].control) = (Some(Team::Blue), 1.0);
        }
        g.look();
        g
    }

    #[test]
    fn a_held_fort_or_spire_takes_a_bearing_on_a_loud_enemy_within_400_m() {
        assert_eq!(Rules::v4().df_range, 400.0);
        let home = Game::new(Rules::v4()).towers[0].at;
        let at = home + Vec2::new(0.0, 300.0);
        let g = found(at, false, Posture::Loud);
        let b: Vec<_> = g.maps[0].bearings.iter().filter(|b| b.drone == g.drone(Team::Red, 0)).collect();
        assert_eq!(b.len(), 1, "the Blue home tower alone: {b:?}");
        assert_eq!(b[0].tower, 0);
        assert!((b[0].angle - std::f32::consts::FRAC_PI_2).abs() < 1e-3, "due east: {}", b[0].angle);
        assert!(g.maps[0].drones[g.drone(Team::Red, 0)].is_none(), "one bearing is no place");
        let far = found(home + Vec2::new(0.0, 450.0), false, Posture::Loud);
        assert!(far.maps[0].bearings.is_empty(), "too far");
        let quiet = found(at, false, Posture::Quiet);
        assert!(quiet.maps[0].bearings.is_empty(), "quiet");
        let mut none = found(at, false, Posture::Loud);
        none.rules.df_range = 0.0;
        none.look();
        assert!(none.maps[0].bearings.is_empty(), "no direction finding in today's game");
    }

    #[test]
    fn two_bearings_on_a_drone_put_it_on_the_map_and_a_depot_takes_none() {
        let t = Game::new(Rules::v4()).towers;
        let at = (t[0].at + t[2].at) / 2.0 + Vec2::new(0.0, 160.0);
        let g = found(at, true, Posture::Loud);
        let scout = g.drone(Team::Red, 0);
        assert_eq!(g.maps[0].bearings.iter().filter(|b| b.drone == scout).count(), 2);
        let s = g.maps[0].drones[scout].expect("found");
        assert!(s.seen && s.at == at);
        let mut depot = Game::new(Rules::v4());
        (depot.towers[1].holder, depot.towers[1].control) = (Some(Team::Blue), 1.0);
        let i = depot.drone(Team::Red, 0);
        depot.drones[i] =
            Drone { at: t[1].at + Vec2::new(300.0, 0.0), alt: 50.0, phase: Phase::Flying, ..depot.drones[i] };
        depot.look();
        assert!(depot.maps[0].bearings.iter().all(|b| b.tower != 1), "a depot takes no bearing");
    }

    #[test]
    fn a_lost_drone_is_replaced_by_the_next_spare_after_the_spare_time() {
        let mid = Vec2::new(0.0, 100.0);
        let (mut g, i) = v4_with(mid, Some(17.0), 1.0);
        g.spares[0] = vec![Airframe::new(Class::Light, Payload::Tagger), Airframe::plain(Class::Heavy)];
        run(&mut g, 2.0);
        assert_eq!(g.drones[i].phase, Phase::Down);
        run(&mut g, 30.0);
        assert_eq!(g.drones[i].phase, Phase::Ground);
        assert_eq!((g.drones[i].class, g.drones[i].payload), (Class::Light, Payload::Tagger));
        assert_eq!(g.battery[i], 150.0, "a light drone's full battery");
        assert_eq!(g.spares[0], vec![Airframe::plain(Class::Heavy)]);
    }

    #[test]
    fn a_lost_drone_with_no_spare_stays_down() {
        let (mut g, i) = v4_with(Vec2::new(0.0, 100.0), Some(17.0), 1.0);
        run(&mut g, 300.0);
        assert_eq!(g.drones[i].phase, Phase::Down);
    }

    #[test]
    fn a_game_starts_with_each_teams_loadout_and_refuses_one_the_rules_do_not_allow() {
        let r = Rules::v4();
        let mut blue = Loadout::squad(&r);
        blue.airframes[4] = Airframe::new(Class::Light, Payload::Tagger);
        blue.airframes.push(Airframe::plain(Class::Light));
        let red = Loadout::squad(&r);
        let g = Game::with_loadouts(r, [&blue, &red]).unwrap();
        assert_eq!(g.drones[4].payload, Payload::Tagger);
        assert_eq!(g.spares, [vec![Airframe::plain(Class::Light)], vec![]]);
        let over = Loadout { airframes: vec![Airframe::plain(Class::Heavy); 6] };
        assert!(Game::with_loadouts(r, [&over, &red]).is_err(), "24 is over 20");
    }

    #[test]
    fn a_drone_that_is_down_counts_for_no_circle_and_scores_no_points_for_the_enemy() {
        let (mut g, i) = charged(Vec2::ZERO, 1.0);
        let centre = g.tower("centre");
        run(&mut g, 2.0);
        assert_eq!(g.drones[i].phase, Phase::Down);
        let control = g.towers[centre].control;
        assert!(control > 0.0, "it moved the bar while it flew");
        run(&mut g, 30.0);
        assert_eq!(
            g.towers[centre].control, 0.0,
            "a drone that is down moves nothing up: the empty circle drifts back"
        );
        assert!((g.score[Team::Red.index()] - 32.0).abs() < 0.2, "only Red's home tower scores");
    }

    #[test]
    fn the_team_knows_the_battery_a_drone_out_of_contact_last_reported() {
        let (mut g, i) = charged(MID, 100.0);
        let red = g.tower("Red home");
        g.towers[red].holder = Some(Team::Red);
        g.towers[red].control = -1.0;
        run(&mut g, 5.0);
        assert!((g.view(Team::Blue).drones[0].battery - 95.0).abs() < 0.2, "in contact");
        let shadow = g.towers[red].at + Vec2::new(-30.0, 0.0);
        fly(&mut g, Team::Blue, 0, shadow);
        g.look();
        run(&mut g, 10.0);
        let seen = g.view(Team::Blue).drones[0];
        assert!(!seen.linked);
        assert!((seen.battery - 95.0).abs() < 0.2, "the last report, not the 85 s it has: {}", seen.battery);
        assert!((g.battery[i] - 85.0).abs() < 0.2);
    }

    #[test]
    fn an_empty_circle_drifts_back_towards_0_and_a_held_tower_towards_its_holders_end() {
        let mut g = Game::new(Rules::default());
        let west = g.tower("west");
        g.towers[west].control = 0.5;
        run(&mut g, 10.0);
        assert!((g.towers[west].control - 0.4).abs() < 1e-3, "{}", g.towers[west].control);
        run(&mut g, 100.0);
        assert_eq!(g.towers[west].control, 0.0, "it stops at 0");
        // Held by Red, half taken back by Blue, then left: back to Red's end, and no further.
        g.towers[west].holder = Some(Team::Red);
        g.towers[west].control = -0.5;
        run(&mut g, 10.0);
        assert!((g.towers[west].control + 0.6).abs() < 1e-3, "{}", g.towers[west].control);
        run(&mut g, 100.0);
        assert_eq!((g.towers[west].control, g.towers[west].holder), (-1.0, Some(Team::Red)));
    }

    #[test]
    fn a_circle_with_a_drone_in_it_does_not_drift() {
        let mut g = Game::new(Rules::default());
        let west = g.tower("west");
        g.towers[west].control = 0.5;
        let at = g.towers[west].at;
        // One Blue and one Red: contested, nothing moves.
        circle(&mut g, Team::Blue, 0, at + Vec2::new(40.0, 0.0));
        circle(&mut g, Team::Red, 1, at + Vec2::new(-40.0, 0.0));
        run(&mut g, 10.0);
        assert_eq!(g.towers[west].control, 0.5);
    }

    /// Blue's first and second drones, `first` and `second` m east of the Red home tower (a fort
    /// held by Red, with a shadow of 160 m).
    fn pickets(first: f32, second: f32) -> Game {
        let mut g = Game::new(Rules::default());
        let red = g.towers[g.tower("Red home")].at;
        fly(&mut g, Team::Blue, 0, red + Vec2::new(0.0, first));
        fly(&mut g, Team::Blue, 1, red + Vec2::new(0.0, second));
        g.look();
        g
    }

    #[test]
    fn a_drone_in_a_shadow_is_in_contact_through_a_friend_in_contact_within_70_m() {
        // 150 m is in the shadow; 210 m is not, and is 60 m away.
        let g = pickets(150.0, 210.0);
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Up);
        assert_eq!(g.silent[g.drone(Team::Blue, 0)], 0.0);
        assert_eq!(link_of(&g, Team::Blue, 1), Link::Up);
    }

    #[test]
    fn a_friend_that_is_too_far_in_a_shadow_on_the_ground_or_down_does_not_relay() {
        assert_eq!(link_of(&pickets(150.0, 230.0), Team::Blue, 0), Link::Cut, "80 m");
        assert_eq!(link_of(&pickets(150.0, 130.0), Team::Blue, 0), Link::Cut, "in the shadow too");
        for phase in [Phase::Ground, Phase::Down] {
            let mut g = pickets(150.0, 210.0);
            let j = g.drone(Team::Blue, 1);
            g.drones[j].phase = phase;
            g.look();
            assert_eq!(link_of(&g, Team::Blue, 0), Link::Cut, "{phase:?}");
        }
    }

    /// A chain of Blue drones from the edge of the Red home shadow inwards, 60 m apart, at 210 m,
    /// 150 m, 90 m and 30 m: the first is out of the shadow, the rest are in it.
    fn chain(hops: u32) -> Game {
        let mut g = Game::new(Rules { mesh_hops: hops, ..Rules::default() });
        let red = g.towers[g.tower("Red home")].at;
        for (i, d) in [210.0, 150.0, 90.0, 30.0].into_iter().enumerate() {
            fly(&mut g, Team::Blue, i, red + Vec2::new(0.0, d));
        }
        g.look();
        g
    }

    #[test]
    fn a_relayed_drone_relays_for_the_next_in_a_chain() {
        let g = chain(3);
        for i in 0..4 {
            assert_eq!(link_of(&g, Team::Blue, i), Link::Up, "drone {i}");
        }
    }

    #[test]
    fn a_chain_is_as_long_as_the_hops_and_no_longer() {
        let g = chain(2);
        assert_eq!(link_of(&g, Team::Blue, 2), Link::Up);
        assert_eq!(link_of(&g, Team::Blue, 3), Link::Cut, "three hops from contact");
        let g = chain(1);
        assert_eq!(link_of(&g, Team::Blue, 1), Link::Up);
        assert_eq!(link_of(&g, Team::Blue, 2), Link::Cut, "one hop: a relayed drone does not relay");
    }

    #[test]
    fn a_chain_breaks_where_a_link_is_down_or_too_far() {
        let mut g = chain(3);
        let j = g.drone(Team::Blue, 1);
        g.drones[j].phase = Phase::Down;
        g.look();
        assert_eq!(link_of(&g, Team::Blue, 2), Link::Cut);
        assert_eq!(link_of(&g, Team::Blue, 3), Link::Cut);
    }

    #[test]
    fn a_game_with_no_mesh_range_has_no_relay() {
        let mut g = pickets(150.0, 210.0);
        g.rules.mesh_range = 0.0;
        g.look();
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Cut);
    }

    #[test]
    fn a_tower_is_held_at_the_end_of_the_bar_and_lost_at_the_middle() {
        let mut g = Game::new(Rules::default());
        let west = g.tower("west");
        let at = g.towers[west].at;
        circle(&mut g, Team::Red, 1, at);
        run(&mut g, 19.9);
        assert_eq!(g.towers[west].holder, None);
        run(&mut g, 0.1);
        assert_eq!(g.towers[west].holder, Some(Team::Red));
        assert_eq!(g.towers[west].control, -1.0, "the control stops at the end");
        let i = g.drone(Team::Red, 1);
        g.drones[i].phase = Phase::Down;
        circle(&mut g, Team::Blue, 0, at);
        run(&mut g, 19.9);
        assert_eq!(g.towers[west].holder, Some(Team::Red));
        run(&mut g, 0.1);
        assert_eq!(g.towers[west].holder, None);
    }

    #[test]
    fn the_spire_scores_one_and_a_half_points_a_second() {
        let mut g = Game::new(Rules::default());
        let centre = g.tower("centre");
        g.towers[centre].holder = Some(Team::Blue);
        g.towers[centre].control = 1.0;
        run(&mut g, 10.0);
        assert!((g.score[0] - 25.0).abs() < 1e-3, "home 10 and spire 15: {:?}", g.score);
    }

    #[test]
    fn each_held_tower_scores_a_point_a_second() {
        let mut g = Game::new(Rules::default());
        run(&mut g, 10.0);
        assert!((g.score[0] - 10.0).abs() < 1e-3 && (g.score[1] - 10.0).abs() < 1e-3, "{:?}", g.score);
    }

    #[test]
    fn the_first_to_the_win_score_wins_and_the_game_stops() {
        let mut g = Game::new(Rules::default());
        g.score = [599.5, 100.0];
        run(&mut g, 1.0);
        assert_eq!(g.outcome, Some(Outcome::Won(Team::Blue)));
        assert_eq!(g.score[0], 600.0, "the score stops at the win");
        let (time, score) = (g.time, g.score);
        run(&mut g, 5.0);
        assert_eq!((g.time, g.score), (time, score), "a finished game does not change");
    }

    #[test]
    fn at_the_end_of_the_clock_more_points_win_and_equal_is_a_draw() {
        let mut g = Game::new(Rules::default());
        g.time = g.rules.duration - 1.0;
        g.score = [10.0, 20.0];
        run(&mut g, 2.0);
        assert_eq!(g.outcome, Some(Outcome::Won(Team::Red)));
        assert_eq!(g.time_left(), 0.0);
        let mut g = Game::new(Rules::default());
        g.time = g.rules.duration - 1.0;
        run(&mut g, 2.0);
        assert_eq!(g.outcome, Some(Outcome::Draw));
    }

    #[test]
    fn a_team_sees_round_its_drones_its_base_and_its_towers_only() {
        let rules = Rules::default();
        let mut g = Game::new(rules);
        let scout = g.drone(Team::Red, 0);
        let blue = g.drone(Team::Blue, 0);
        let sees = |g: &Game| g.maps[Team::Blue.index()].drones[scout].is_some_and(|s| s.seen);
        // Near a Blue drone in the middle of the field.
        fly(&mut g, Team::Blue, 0, Vec2::ZERO);
        fly(&mut g, Team::Red, 0, Vec2::new(149.0, 0.0));
        g.look();
        assert!(sees(&g));
        // Out of the drone's sight, and out of the home tower's (200 m round (-430, 0)).
        g.drones[scout].at = Vec2::new(151.0, 0.0);
        g.look();
        assert!(!sees(&g));
        // Near the Blue home tower, with the Blue drone back at the base.
        g.drones[blue] = Game::new(rules).drones[blue];
        g.drones[scout].at = Vec2::new(-430.0 + 199.0, 0.0);
        g.look();
        assert!(sees(&g));
        // A neutral tower gives no sight.
        g.drones[scout].at = g.towers[g.tower("west")].at + Vec2::new(10.0, 0.0);
        g.look();
        assert!(!sees(&g));
        // Near the Blue base, on the ground, in its clearing.
        g.drones[scout].at = rules.base(Team::Blue) + Vec2::new(0.0, 60.0);
        g.drones[scout].phase = Phase::Ground;
        g.look();
        assert!(sees(&g));
        // A crashed drone is not seen.
        g.drones[scout].phase = Phase::Down;
        g.look();
        assert!(!sees(&g));
    }

    #[test]
    fn the_trees_hide_a_drone_below_them_from_an_eye_that_looks_along_the_ground() {
        let mut g = Game::new(Rules::default());
        let scout = g.drone(Team::Red, 0);
        let sees = |g: &Game| g.maps[Team::Blue.index()].drones[scout].is_some_and(|s| s.seen);
        // Blue's home tower sees down its lanes: leave it out of this.
        g.towers[0].holder = None;
        // Blue's drone is low in the mid lane; Red's is low in the east lane, 130 m off.
        let lane = |name| g.map.lanes.iter().find(|l| l.name == name).unwrap().clone();
        let (mid, east) = (lane(map::LaneName::Mid), lane(map::LaneName::East));
        let blue = mid.at(230.0);
        fly_low(&mut g, Team::Blue, 0, blue);
        let p = east.at(0.35 * east.through[0].distance(east.through[1]));
        fly_low(&mut g, Team::Red, 0, p);
        assert!(p.distance(blue) < 150.0 && !g.map.line_open(p, blue));
        g.look();
        assert!(!sees(&g), "the trees are between them");
        // The same drone above the trees is seen.
        g.drones[scout].alt = 50.0;
        g.look();
        assert!(sees(&g));
        // Low in the same lane, it is seen along the lane.
        fly_low(&mut g, Team::Red, 0, mid.at(330.0));
        g.look();
        assert!(sees(&g));
        // A drone above the trees looks down on a low drone near it, but only near.
        fly(&mut g, Team::Blue, 0, Vec2::new(-200.0, 40.0));
        fly_low(&mut g, Team::Red, 0, p);
        g.look();
        assert!(!sees(&g), "{} m is past looking down", Vec2::new(-200.0, 40.0).distance(p));
        fly_low(&mut g, Team::Red, 0, Vec2::new(-250.0, 0.0));
        g.look();
        assert!(sees(&g), "about 64 m below");
    }

    #[test]
    fn a_tower_sees_a_low_drone_down_its_lanes_and_in_its_clearing_but_not_in_the_forest() {
        let mut g = Game::new(Rules::default());
        let scout = g.drone(Team::Red, 0);
        let sees = |g: &Game| g.maps[Team::Blue.index()].drones[scout].is_some_and(|s| s.seen);
        // Blue's home tower is held: it sees from above the trees, 200 m round.
        fly_low(&mut g, Team::Red, 0, Vec2::new(-430.0 + 150.0, 0.0));
        g.look();
        assert!(sees(&g), "down the mid lane");
        fly_low(&mut g, Team::Red, 0, Vec2::new(-430.0 + 40.0, 0.0));
        g.look();
        assert!(sees(&g), "in the clearing");
        g.drones[scout].phase = Phase::Down;
        g.look();
        assert!(!sees(&g));
    }

    fn link_of(g: &Game, team: Team, k: usize) -> Link {
        g.link(g.drone(team, k))
    }

    #[test]
    fn a_drone_near_a_tower_of_the_enemy_is_cut_and_after_the_timeout_lost() {
        let mut g = Game::new(Rules::default());
        let red_home = g.towers[4].at;
        fly(&mut g, Team::Blue, 0, red_home + Vec2::new(-159.0, 0.0));
        g.look();
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Cut);
        run(&mut g, 44.9);
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Cut);
        run(&mut g, 0.1);
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Lost);
        // Out of the shadow, in contact at once, and the clock starts again.
        let i = g.drone(Team::Blue, 0);
        g.drones[i].at = red_home + Vec2::new(-161.0, 0.0);
        run(&mut g, 0.1);
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Up);
        assert_eq!(g.silent[i], 0.0);
    }

    #[test]
    fn only_a_tower_the_enemy_holds_blocks_the_radio_at_any_height() {
        let mut g = Game::new(Rules::default());
        let red_home = g.towers[4].at;
        fly(&mut g, Team::Blue, 0, red_home + Vec2::new(-100.0, 0.0));
        let i = g.drone(Team::Blue, 0);
        g.drones[i].alt = 100.0;
        g.look();
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Cut, "the shadow is as tall as the sky");
        g.towers[4].holder = None;
        g.look();
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Up, "a tower that nobody holds");
        g.towers[4].holder = Some(Team::Blue);
        g.look();
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Up, "a tower of its own team");
        g.towers[4].holder = Some(Team::Red);
        g.drones[i].phase = Phase::Down;
        g.look();
        assert_eq!(link_of(&g, Team::Blue, 0), Link::Up, "a crashed drone sends what it can");
    }

    #[test]
    fn a_drone_out_of_contact_sends_no_telemetry_and_sees_nothing_for_its_team() {
        let mut g = Game::new(Rules::default());
        let red_home = g.towers[4].at;
        let scout = g.drone(Team::Red, 0);
        // In contact first, high over the middle: the map has it there.
        fly(&mut g, Team::Blue, 0, Vec2::new(-300.0, 0.0));
        g.look();
        let blue = g.drone(Team::Blue, 0);
        assert!(g.view(Team::Blue).drones[0].linked);
        // Then into the shadow, with a scout beside it.
        fly(&mut g, Team::Blue, 0, red_home + Vec2::new(-100.0, 0.0));
        fly(&mut g, Team::Red, 0, red_home + Vec2::new(-100.0, 50.0));
        run(&mut g, 5.0);
        let view = g.view(Team::Blue);
        let d = view.drones[0];
        assert!(!d.linked && (d.silent - 5.0).abs() < 1e-3, "{d:?}");
        assert_eq!(d.at, Vec2::new(-300.0, 0.0), "the telemetry is from when it was last heard");
        assert!(!g.maps[Team::Blue.index()].drones[scout].is_some_and(|s| s.seen), "no picture, no sight");
        assert!(g.maps[Team::Blue.index()].drones[blue].is_some_and(|s| !s.seen));
        // The enemy's map is not affected: Red's tower sees the drone.
        assert!(g.maps[Team::Red.index()].drones[blue].is_some_and(|s| s.seen));
    }

    #[test]
    fn a_drone_out_of_sight_stays_where_it_was_last_seen() {
        let mut g = Game::new(Rules::default());
        let scout = g.drone(Team::Red, 0);
        fly(&mut g, Team::Blue, 0, Vec2::ZERO);
        fly(&mut g, Team::Red, 0, Vec2::new(100.0, 0.0));
        run(&mut g, 1.0);
        g.drones[scout].at = Vec2::new(300.0, 250.0);
        run(&mut g, 3.0);
        let s = g.maps[Team::Blue.index()].drones[scout].unwrap();
        assert!(!s.seen);
        assert_eq!(s.at, Vec2::new(100.0, 0.0));
        assert!((g.time - s.time - 3.0).abs() < 1e-3);
    }

    #[test]
    fn a_team_knows_its_own_drones_and_towers() {
        let mut g = Game::new(Rules { drones: 3, ..Rules::default() });
        g.look();
        let blue = &g.maps[Team::Blue.index()];
        assert!(blue.drones[..3].iter().all(|s| s.is_some_and(|s| s.seen)));
        assert!(blue.drones[3..].iter().all(|s| s.is_none()), "Red's base is far from Blue's");
        assert!(blue.towers[0].seen && !blue.towers[2].seen && !blue.towers[4].seen);
    }

    #[test]
    fn a_tower_on_a_map_changes_only_when_the_team_sees_it() {
        let mut g = Game::new(Rules::default());
        let east = g.tower("east");
        let at = g.towers[east].at;
        circle(&mut g, Team::Red, 1, at);
        run(&mut g, 20.0);
        assert_eq!(g.towers[east].holder, Some(Team::Red));
        assert_eq!(g.maps[Team::Blue.index()].towers[east].holder, None);
        assert_eq!(g.maps[Team::Red.index()].towers[east].holder, Some(Team::Red));
        circle(&mut g, Team::Blue, 0, at + Vec2::new(-145.0, 0.0));
        g.look();
        let s = g.maps[Team::Blue.index()].towers[east];
        assert_eq!((s.holder, s.seen), (Some(Team::Red), true));
    }

    #[test]
    fn a_drone_senses_the_enemy_in_its_range_and_the_site_view_leaves_out_what_only_drones_saw() {
        let mut g = Game::new(Rules::default());
        let east = Vec2::new(0.0, 300.0);
        fly(&mut g, Team::Blue, 0, east);
        fly(&mut g, Team::Red, 0, east + Vec2::new(0.0, 50.0));
        fly(&mut g, Team::Red, 1, east + Vec2::new(0.0, 900.0));
        g.step(0.1);
        let (blue, scout, far) = (g.drone(Team::Blue, 0), g.drone(Team::Red, 0), g.drone(Team::Red, 1));
        assert_eq!(g.drone_senses(blue), vec![scout], "the near one, not the far one ({far})");
        assert!(g.view(Team::Blue).enemies.iter().any(|e| e.k == 0 && e.seen), "the team sees it through its drone");
        assert!(g.site_view(Team::Blue).enemies.is_empty(), "its sites see nothing of it");
    }
}

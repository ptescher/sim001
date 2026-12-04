//! How a drone flies its order, as far as the game cares: where it circles, and how high, and for
//! an order flown low, the way along the lanes. The server sends these as plans; anything that
//! flies drones for the game (a headless arena) uses the same numbers.

use crate::Team;
use crate::map::{LaneName, Map, TOWER_CLEARING};
use glam::Vec2;

/// How far out a drone circles what it is sent to (m): inside a tower's circle of 60 m.
pub const ORBIT_RADIUS: f32 = 40.0;
/// Red circles this much wider than Blue (m). The two teams meet at a tower they both want, and
/// drones that circle the same circle meet head on (one team comes from the south, the other from
/// the north: they go round opposite ways) inside the envelope's separation zone (a drone in the
/// way is escaped from, and a low drone that escapes leaves the clearing). Rings this far apart
/// do not meet unless a drone is well off its circle.
pub const RED_RING: f32 = 10.0;

/// How far out a drone of `team` circles (m): its own ring.
pub fn orbit_radius(team: Team) -> f32 {
    ORBIT_RADIUS + if team == Team::Red { RED_RING } else { 0.0 }
}

/// Of the two drones with the same number, one in each team, the one that flies the higher (by 4 m
/// circling, 0.35 m low): Blue's even drones and Red's odd ones. Each team has about as many
/// drones above their twins as below (with five a team, Blue three and Red two), so neither team
/// is the one that always comes down last into a tower's circle. (When Red's all flew higher, the Blue seat won 68 % of the arena's games between two
/// equal commanders.)
pub fn higher(team: Team, k: usize) -> bool {
    k.is_multiple_of(2) == (team == Team::Blue)
}

/// The height drone `k` of `team` circles at (m): each its own, 4 m apart, so that drones at the
/// same tower are apart above and below. Well over the trees (20 to 30 m): a drone dips 15 m or
/// more in a hard turn.
pub fn orbit_height(team: Team, k: usize) -> f32 {
    55.0 + 8.0 * k as f32 + if higher(team, k) { 4.0 } else { 0.0 }
}

/// The height drone `k` of `team` circles at when it flies low (m): below the treetops (20 m),
/// where it takes a tower, and over the AGENT envelope's least height (its floor of 8 m and 8 m
/// more), each its own: all five drones of a team fit in the 4 m between.
pub fn low_height(team: Team, k: usize) -> f32 {
    16.0 + 0.7 * k as f32 + if higher(team, k) { 0.35 } else { 0.0 }
}

/// How far ahead along its way a drone aims, so that it follows a lane (m).
const LOOKAHEAD: f32 = 70.0;
/// A drone below the treetops goes no further than this (m) to climb where there is room.
const CLIMB_REACH: f32 = 100.0;
/// A drone that cannot aim [`LOOKAHEAD`] m on without cutting into the trees aims this much nearer
/// at a time (m).
const AIM_STEP: f32 = 10.0;
/// A drone this near the end of its way (m) has arrived: it is well inside the clearing, and turns
/// there, not in the lane.
const ARRIVED: f32 = 35.0;
/// A drone that circles stays at it while it is within this of the end of the way (m).
const STAYS: f32 = 75.0;
/// The circle a drone flies at the end of its way is this far to the right of where the way ends
/// (m), so that the way runs along it: the drone flies on into the circle and is not turned
/// across the lane. The circle stays inside the tower's circle (60 m) with its radius of 40 m.
const TANGENT: f32 = 15.0;
/// The circle and its offset stay inside this far from the tower (m): the tower's circle is 60 m.
const INSIDE: f32 = 55.0;

/// How far to the right of the end of its way the circle of `team` is (m): at most [`TANGENT`], and
/// less for the wider ring, so that the whole circle is inside the tower's circle.
fn tangent(team: Team) -> f32 {
    TANGENT.min(INSIDE - orbit_radius(team))
}
/// Above this height (m) a drone is clear of the trees and flies on.
const CLEAR: f32 = 45.0;
/// A drone that has come down below this height (m) in the clearing of a tower it takes stays
/// down while it is in the clearing, however far it strays from its circle: to climb out in a hard
/// turn, among the trees, is how it was lost.
const DOWN: f32 = 30.0;

/// How a drone gets to its order: straight over the forest, or low along the lanes.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Where the order is (the tower, the point, the base).
    pub target: Vec2,
    pub low: bool,
    /// The way along the lanes, corner to corner, for a drone that flies low. Empty for a drone
    /// that goes straight.
    pub path: Vec<Vec2>,
    /// The lane the way is mostly along.
    pub lane: Option<LaneName>,
    /// The drone circles low at the end (the target is in a clearing, or on the lake); if not,
    /// it climbs above the trees and circles high.
    pub circle_low: bool,
    /// Where a drone that circles high after a low way climbs: the middle of the clearing at the
    /// end of the way.
    pub climb_at: Vec2,
}

/// The plan for a drone at `from` to fly to `target`, `low` or high.
pub fn plan(map: &Map, from: Vec2, target: Vec2, low: bool) -> Plan {
    // A drone is never sent into the mountains: it goes to the foot of them.
    let target = map.keep_clear(target);
    let straight = Plan { target, low, path: vec![], lane: None, circle_low: false, climb_at: target };
    if !low {
        return straight;
    }
    let circle_low = map.in_clearing(target);
    let end = if circle_low { target } else { map.nearest_clearing(target).at };
    match map.path(map.nearest_open(from), end) {
        Some(path) => Plan { target, low, path: path.points, lane: path.lane, circle_low, climb_at: end },
        None => straight,
    }
}

/// The plan for a drone at `from` sent to take the tower at `tower`, `low` or high.
/// Flown high it goes straight over the forest; flown low, along the lanes. Either way it circles
/// the tower low: only a low drone takes a tower.
pub fn take(map: &Map, from: Vec2, tower: Vec2, low: bool) -> Plan {
    Plan { circle_low: true, ..plan(map, from, tower, low) }
}

/// What a drone is told to do now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leg {
    /// Circle the point, or fly to it.
    pub orbit: bool,
    pub point: Vec2,
    pub alt: f32,
    /// How far out it circles (m).
    pub radius: f32,
}

/// The leg of drone `k` of `team`, at `pos` and `alt` now, for `plan`.
pub fn leg(map: &Map, plan: &Plan, team: Team, k: usize, pos: Vec2, alt: f32) -> Leg {
    let high = orbit_height(team, k);
    let radius = orbit_radius(team);
    let circle = |point: Vec2, alt: f32| Leg { orbit: true, point, alt, radius };
    if !plan.low || plan.path.is_empty() {
        // A drone that came over the forest to circle low comes down once it is on its circle,
        // in the clearing, and stays down.
        let near = pos.distance(plan.target);
        if plan.circle_low && (near <= radius + 20.0 || (alt < DOWN && near <= TOWER_CLEARING)) {
            return circle(plan.target, low_height(team, k));
        }
        // A drone that is still below the treetops (it has just taken off, or it was flying low)
        // climbs before it goes: in the clearing it is in, or along the lane to the nearest one.
        if alt < CLEAR {
            // In a place with no clearings, on a circle with room round it, if it is near.
            if let Some(at) = map.room_to_climb(pos, radius).filter(|at| at.distance(pos) <= CLIMB_REACH) {
                return circle(at, high);
            }
            let clearing = map.nearest_clearing(pos);
            if map.in_clearing(pos) {
                return circle(clearing.at, high);
            }
            return match map.path(map.nearest_open(pos), clearing.at) {
                Some(path) => Leg { orbit: false, point: aim(map, &path.points, pos), alt: high, radius: 0.0 },
                None => circle(plan.target, high),
            };
        }
        return circle(plan.target, high);
    }
    // Over the forest, stay up until over open ground.
    if !map.open(pos) {
        return Leg { orbit: false, point: map.nearest_open(pos), alt: high, radius: 0.0 };
    }
    let end = *plan.path.last().unwrap();
    // Arrived: well inside the clearing; and once it circles, it stays on the circle.
    let beside_of = |c: Vec2| c + right_of(&plan.path) * tangent(team);
    let circling = pos.distance(end) <= STAYS
        && pos.distance(beside_of(if plan.circle_low { plan.target } else { plan.climb_at })) <= radius + 20.0;
    if pos.distance(end) <= ARRIVED || circling {
        let beside = |c: Vec2| c + right_of(&plan.path) * tangent(team);
        return if plan.circle_low {
            circle(beside(plan.target), low_height(team, k))
        } else if alt < CLEAR {
            // Climb inside the clearing, then fly over the trees.
            circle(beside(plan.climb_at), high)
        } else {
            circle(plan.target, high)
        };
    }
    // The way runs on past its end, so that the drone is never sent to a point it is about to
    // arrive at (the executor turns a drone round on arrival): it flies on in the lane until it is
    // in the clearing, and then circles.
    let mut way = plan.path.clone();
    let n = way.len();
    if n >= 2 {
        way.push(way[n - 1] + (way[n - 1] - way[n - 2]).normalize_or_zero() * LOOKAHEAD);
    }
    Leg { orbit: false, point: aim(map, &way, pos), alt: low_height(team, k), radius: 0.0 }
}

/// The point a drone at `pos` aims at along its way: [`LOOKAHEAD`] m on, or nearer, where the
/// straight line to it would cut a corner into the trees.
fn aim(map: &Map, way: &[Vec2], pos: Vec2) -> Vec2 {
    let mut d = LOOKAHEAD;
    loop {
        let p = ahead(way, pos, d);
        if d <= AIM_STEP || map.line_clear(pos, p) {
            return p;
        }
        d -= AIM_STEP;
    }
}

/// The direction to the right of the way's last leg.
fn right_of(path: &[Vec2]) -> Vec2 {
    let n = path.len();
    if n < 2 {
        return Vec2::ZERO;
    }
    let d = (path[n - 1] - path[n - 2]).normalize_or_zero();
    Vec2::new(-d.y, d.x)
}

/// The point `d` m further along the polyline `path` than the point of it nearest `pos`.
fn ahead(path: &[Vec2], pos: Vec2, d: f32) -> Vec2 {
    if path.len() < 2 {
        return path.first().copied().unwrap_or(pos);
    }
    let mut best = (f32::MAX, 0usize, 0.0f32);
    for (i, s) in path.windows(2).enumerate() {
        let ab = s[1] - s[0];
        let t = ((pos - s[0]).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let dist = pos.distance(s[0] + ab * t);
        if dist < best.0 {
            best = (dist, i, t * ab.length());
        }
    }
    let (_, mut i, mut s) = best;
    let mut left = d;
    loop {
        let len = path[i].distance(path[i + 1]);
        if s + left <= len {
            return path[i].lerp(path[i + 1], (s + left) / len.max(1e-6));
        }
        left -= len - s;
        s = 0.0;
        i += 1;
        if i + 1 >= path.len() {
            return *path.last().unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neither_team_always_flies_above_the_other_and_twins_stay_apart() {
        for k in 0..5 {
            assert_ne!(higher(Team::Blue, k), higher(Team::Red, k), "one of the two twins is higher");
            assert!((orbit_height(Team::Blue, k) - orbit_height(Team::Red, k)).abs() >= 4.0);
            assert!((low_height(Team::Blue, k) - low_height(Team::Red, k)).abs() >= 0.35);
        }
        let above = |t: Team| (0..5).filter(|&k| higher(t, k)).count();
        assert!(above(Team::Blue) >= 2 && above(Team::Red) >= 2, "each team has drones above and below");
    }
    use crate::Rules;

    fn map() -> Map {
        Map::new(&Rules::default())
    }

    #[test]
    fn drones_circle_inside_the_circle_each_at_a_height_of_its_own() {
        let rules = Rules::default();
        assert!(ORBIT_RADIUS < rules.circle_radius);
        let mut heights: Vec<f32> = Team::BOTH.iter().flat_map(|&t| (0..3).map(move |k| orbit_height(t, k))).collect();
        heights.sort_by(f32::total_cmp);
        assert!(heights.windows(2).all(|w| w[1] - w[0] >= 4.0), "{heights:?}");
        // High, well over the trees: a drone that circles there watches a tower, it does not take it.
        assert!(heights[0] >= rules.treetop + 30.0 && heights[0] > rules.circle_ceiling);
    }

    #[test]
    fn a_low_drone_flies_below_the_treetops_and_above_the_floor_each_at_a_height_of_its_own() {
        let rules = Rules::default();
        // Every drone of each team: a low drone above the treetops could not take a tower.
        let n = rules.drones;
        let mut heights: Vec<f32> = Team::BOTH.iter().flat_map(|&t| (0..n).map(move |k| low_height(t, k))).collect();
        heights.sort_by(f32::total_cmp);
        assert!(heights.windows(2).all(|w| w[1] - w[0] >= 0.3), "{heights:?}");
        assert!(heights[0] >= 16.0 && heights[2 * n - 1] < rules.circle_ceiling, "{heights:?}");
    }

    #[test]
    fn the_two_teams_circle_a_tower_on_rings_that_keep_them_out_of_each_others_separation_zone() {
        // The executor's separation zone: 4 m and the buffer of 3 m (`AGENT_SEP`), both ways. Red
        // and Blue go round a tower they both take in opposite directions, so on one circle they
        // meet head on and the envelope escapes (and a low drone that escapes leaves the clearing).
        let zone = 4.0 + 3.0;
        let (blue, red) = (orbit_radius(Team::Blue), orbit_radius(Team::Red));
        assert!(red - blue >= zone + 3.0, "rings {blue} and {red} m");
        // Each ring, with the circle's offset of a lane approach, is inside the tower's circle of 60
        // m, and a drone that is 25 m off it is still in the clearing.
        let rules = Rules::default();
        for t in Team::BOTH {
            assert!(orbit_radius(t) + tangent(t) <= rules.circle_radius - 5.0, "{t:?}");
            assert!(orbit_radius(t) + tangent(t) + 25.0 <= TOWER_CLEARING, "{t:?}");
            // And the executor can fly it: at least the turn radius of a plane at 18 m/s and 85 % of
            // a 50 degree bank, with a tenth to spare (`cognition_executor`'s `orbit_radius`).
            assert!(orbit_radius(t) >= 1.1 * 18.0 * 18.0 / (9.80665 * (0.85f32 * 50.0).to_radians().tan()) - 1.0);
        }
    }

    #[test]
    fn a_low_drone_that_strays_from_its_circle_in_the_clearing_stays_down_and_does_not_climb_out() {
        let m = map();
        let p = take(&m, m.bases[0], m.towers[1], false);
        for team in Team::BOTH {
            for k in 0..5 {
                // 65 to 79 m from the tower, under the treetops, in its clearing: the circle's own
                // limit (60 m) once sent it back up to its high height, in a hard turn among the
                // trees.
                for d in [65.0, 72.0, 79.0] {
                    let l = leg(&m, &p, team, k, m.towers[1] + Vec2::new(d, 0.0), 18.0);
                    assert!(l.orbit && l.point == m.towers[1], "{l:?}");
                    assert_eq!(l.alt, low_height(team, k), "{team:?} {k} {d}");
                }
                // High up, the same distance: it flies on at its height until it is on its circle.
                let l = leg(&m, &p, team, k, m.towers[1] + Vec2::new(76.0, 0.0), 60.0);
                assert_eq!(l.alt, orbit_height(team, k));
            }
        }
    }

    #[test]
    fn a_high_order_goes_straight_and_circles_at_the_target() {
        let m = map();
        let p = plan(&m, m.towers[0], m.towers[1], false);
        assert!(p.path.is_empty() && p.lane.is_none() && !p.circle_low);
        let l = leg(&m, &p, Team::Blue, 0, m.towers[0], 60.0);
        assert_eq!((l.orbit, l.point, l.alt, l.radius), (true, m.towers[1], orbit_height(Team::Blue, 0), ORBIT_RADIUS));
    }

    #[test]
    fn a_drone_below_the_treetops_climbs_in_its_clearing_before_a_high_order_takes_it_away() {
        let m = map();
        let p = plan(&m, m.bases[0], m.towers[1], false);
        // Just off the ground at the base: circle over the base, up to its height.
        let l = leg(&m, &p, Team::Blue, 2, m.bases[0] + Vec2::new(0.0, 10.0), 15.0);
        assert_eq!((l.orbit, l.point, l.alt), (true, m.bases[0], orbit_height(Team::Blue, 2)));
        // High enough: on to the tower.
        let l = leg(&m, &p, Team::Blue, 2, m.bases[0] + Vec2::new(0.0, 10.0), 60.0);
        assert_eq!((l.orbit, l.point), (true, m.towers[1]));
        // Flying low in a lane and told to go high: it follows the lane to a clearing, climbing.
        let in_lane = Vec2::new(-300.0, 0.0);
        let l = leg(&m, &p, Team::Blue, 2, in_lane, 12.0);
        assert!(!l.orbit && l.alt == orbit_height(Team::Blue, 2) && m.open(l.point), "{l:?}");
    }

    #[test]
    fn a_low_order_to_a_tower_goes_along_the_west_lane_and_circles_low() {
        let m = map();
        let p = plan(&m, m.towers[0], m.towers[1], true);
        assert_eq!(p.lane, Some(LaneName::West));
        assert!(p.circle_low);
        // On the way it aims ahead along the lane, low.
        let l = leg(&m, &p, Team::Blue, 1, m.towers[0], 15.0);
        assert!(!l.orbit && l.alt == low_height(Team::Blue, 1));
        assert!(m.open(l.point) && l.point.distance(m.towers[0]) > 50.0);
        // At the end it circles the tower, low.
        let l = leg(&m, &p, Team::Blue, 1, m.towers[1] + Vec2::new(10.0, 10.0), 13.0);
        assert_eq!((l.orbit, l.alt), (true, low_height(Team::Blue, 1)));
        assert!((l.point.distance(m.towers[1]) - TANGENT).abs() < 0.01, "a circle beside the way's end");
        assert!(l.radius + TANGENT < crate::map::TOWER_CLEARING - 20.0, "it circles well inside the clearing");
        assert!(l.radius + TANGENT <= 60.0, "and inside the tower's circle");
    }

    #[test]
    fn a_low_order_to_the_forest_goes_to_the_clearing_climbs_and_circles_high() {
        let m = map();
        let target = Vec2::new(-100.0, 100.0);
        assert!(!m.open(target));
        let p = plan(&m, m.towers[0], target, true);
        assert_eq!(p.lane, Some(LaneName::Mid));
        assert!(!p.circle_low && p.climb_at == m.towers[2]);
        let at_end = m.towers[2] + Vec2::new(20.0, 0.0);
        let low = leg(&m, &p, Team::Red, 2, at_end, 15.0);
        assert!(low.orbit && low.point.distance(m.towers[2]) < 16.0, "{low:?}");
        assert!(low.alt >= 55.0, "it climbs in the clearing");
        let up = leg(&m, &p, Team::Red, 2, at_end, 60.0);
        assert_eq!((up.orbit, up.point), (true, target));
    }

    #[test]
    fn a_low_order_to_where_the_drone_is_has_no_way_to_go() {
        let m = map();
        // Over the node of the lane nearest the tower, sent to the tower: a way of one point.
        let p = plan(&m, m.towers[1], m.towers[1], true);
        assert_eq!(p.path.len(), 1);
        let l = leg(&m, &p, Team::Red, 0, m.towers[1] + Vec2::new(0.0, 30.0), 12.0);
        assert!(l.orbit, "it is there: it circles");
        // And a drone sent low to a tower 100 m up the lane, from just before the end of the way.
        let q = plan(&m, m.towers[0], m.towers[0] + Vec2::new(60.0, 0.0), true);
        let _ = leg(&m, &q, Team::Blue, 0, m.towers[0], 12.0);
    }

    #[test]
    fn a_drone_over_the_forest_stays_up_until_it_is_over_open_ground() {
        let m = map();
        let p = plan(&m, Vec2::new(-100.0, 150.0), m.towers[1], true);
        let from = Vec2::new(-100.0, 150.0);
        assert!(!m.open(from));
        let l = leg(&m, &p, Team::Blue, 0, from, 50.0);
        assert!(!l.orbit && m.open(l.point) && l.alt >= 55.0, "{l:?}");
    }

    #[test]
    fn the_leg_never_aims_off_the_lane() {
        let m = map();
        let p = plan(&m, m.bases[0], m.towers[3], true);
        let mut pos = m.bases[0];
        for _ in 0..200 {
            let l = leg(&m, &p, Team::Blue, 0, pos, 14.0);
            assert!(m.open(l.point), "{:?} aims at {}", l, l.point);
            if l.orbit {
                break;
            }
            pos += (l.point - pos).normalize_or_zero() * 15.0;
            assert!(m.open(pos), "a drone flying straight at its aim is off the lane at {pos}");
        }
    }

    /// A drone sent high to take a tower crosses the forest high, and circles the tower low: only
    /// a low drone takes it. It comes down only once it is on its circle in the tower's clearing,
    /// so it never sinks into the trees; and once low there, it stays low.
    #[test]
    fn a_take_order_flown_high_comes_down_to_circle_the_tower() {
        let (m, rules) = (map(), Rules::default());
        let (team, k) = (Team::Blue, 1);
        let west = m.towers[1];
        let base = rules.base(team);
        let p = take(&m, base, west, false);
        assert!(p.path.is_empty() && p.circle_low, "{p:?}");
        let far = leg(&m, &p, team, k, base, 60.0);
        assert!(far.orbit && far.point == west && far.alt == orbit_height(team, k), "{far:?}");
        // Over the forest near the tower, still high.
        let near = west + (base - west).normalize() * 120.0;
        assert!(!m.in_clearing(near) || near.distance(west) > ORBIT_RADIUS + 20.0);
        assert_eq!(leg(&m, &p, team, k, near, 60.0).alt, orbit_height(team, k));
        // On its circle, it comes down, and stays down.
        let on = west + Vec2::new(ORBIT_RADIUS, 0.0);
        for alt in [60.0, 17.0] {
            let l = leg(&m, &p, team, k, on, alt);
            assert!(l.orbit && l.point.distance(west) < 1.0 && l.alt == low_height(team, k), "at {alt} m: {l:?}");
            assert!(l.alt < rules.circle_ceiling);
        }
        // Flown low, it circles low too.
        assert!(take(&m, base, west, true).circle_low);
    }
}

#[cfg(all(test, feature = "place"))]
mod alpine {
    use super::*;
    use crate::Rules;
    use crate::ground::WAY_CLEAR;

    /// A drone that flies straight at the point of its leg, 3 m at a time, from `from` to `to` low:
    /// the least gap it keeps to the trees' crowns while it is low, or `None` with no low way.
    fn least_gap(map: &Map, from: Vec2, to: Vec2) -> Option<(f32, Vec2)> {
        let g = map.ground.as_ref().unwrap();
        let plan = take(map, from, to, true);
        if plan.path.is_empty() {
            return None;
        }
        let (mut pos, mut worst) = (from, (f32::MAX, from));
        for _ in 0..3000 {
            let leg = leg(map, &plan, Team::Blue, 4, pos, low_height(Team::Blue, 4));
            if leg.orbit {
                break;
            }
            pos += (leg.point - pos).clamp_length_max(3.0);
            let gap = g.tree_gap(pos);
            if leg.alt < CLEAR && gap < worst.0 {
                worst = (gap, pos);
            }
        }
        Some(worst)
    }

    #[test]
    fn a_light_quad_that_follows_its_low_way_keeps_clear_of_the_trees_round_its_corners() {
        let map = Map::new(&Rules::alpine());
        let g = map.ground.clone().unwrap();
        // The way that took a light quad of Red's into a tree at the edge of the woods.
        let (gap, at) = least_gap(&map, Vec2::new(-815.0, 395.0), Vec2::new(-325.0, 185.0)).unwrap();
        assert!(gap >= WAY_CLEAR - 1.0, "{gap:.1} m from a tree at {at}");
        let mut ways = 0;
        for seed in 0..3 {
            let d = g.draw(seed);
            for base in d.bases {
                for t in &d.towers {
                    if let Some((gap, at)) = least_gap(&map, base, t.at) {
                        ways += 1;
                        assert!(gap >= WAY_CLEAR - 1.0, "{seed}: {base} to {}: {gap:.1} m from a tree at {at}", t.name);
                    }
                }
            }
        }
        assert!(ways >= 10, "{ways} low ways");
    }

    #[test]
    fn a_drone_below_the_treetops_in_a_small_clearing_climbs_where_there_is_room_for_its_circle() {
        let map = Map::new(&Rules::alpine());
        let g = map.ground.clone().unwrap();
        let (mut small, mut room_near) = (0, 0);
        for i in -60..60 {
            for j in -60..60 {
                let pos = Vec2::new(i as f32 * 20.0, j as f32 * 20.0);
                let depth = -g.open_distance(pos);
                if !(5.0..40.0).contains(&depth) {
                    continue;
                }
                small += 1;
                let leg = leg(&map, &plan(&map, pos, -pos, false), Team::Red, 2, pos, 18.0);
                let room_at = map.room_to_climb(pos, orbit_radius(Team::Red)).unwrap();
                if room_at.distance(pos) <= CLIMB_REACH {
                    room_near += 1;
                    assert!(leg.orbit && leg.point == room_at, "{pos}: it climbs at {room_at}, not {leg:?}");
                    let room = -g.open_distance(leg.point);
                    assert!(
                        room >= leg.radius + crate::ground::CLIMB_ROOM,
                        "{pos}: {room} m of room for {}",
                        leg.radius
                    );
                }
            }
        }
        assert!(room_near >= small / 10, "{room_near} of {small} small clearings have room near");
    }
}

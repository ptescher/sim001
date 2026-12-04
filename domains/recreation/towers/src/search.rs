//! The search of a map the team does not know (`expectations/09-towers/alpine/05-search.expect`).
//!
//! The commander knows the place: where there is ground that has room for a tower. It splits that
//! ground into parts about [`PART`] m across, and sends each drone that has nothing to take to
//! the nearest part that no drone of its team has looked at. Two drones do not search the same
//! part. A part is looked at once a drone of the team flies within [`LOOKED`] m of its point.

use glam::Vec2;

use crate::ground::{self, Place};
use crate::{Rules, Team};

/// How big a part of the valley is (m): a drone that circles high over its point sees a tower
/// anywhere in it.
pub const PART: f32 = 150.0;
/// A drone this near a part's point (m) has looked at the part.
pub const LOOKED: f32 = 60.0;

/// The parts of the valley to search, which of them the team has looked at, and which part each
/// drone searches.
#[derive(Clone, Debug)]
pub struct Search {
    parts: Vec<Vec2>,
    looked: Vec<bool>,
    by: Vec<Option<usize>>,
}

impl Search {
    /// A search of these parts (each by the point a drone flies to) by `drones` drones.
    pub fn new(parts: Vec<Vec2>, drones: usize) -> Search {
        Search { looked: vec![false; parts.len()], parts, by: vec![None; drones] }
    }

    /// The search of the place of the rules by `team`: the ground that has room for a tower, in
    /// parts, but for what is too near the team's own base for a tower to stand.
    pub fn of(rules: &Rules, team: Team) -> Search {
        let base = rules.base(team);
        let spots: Vec<Vec2> = match rules.place {
            Place::Alpine => ground::alpine().spots().1,
            Place::Valley => {
                let r = rules.field_radius;
                let n = (r / PART).ceil() as i32;
                (-n..=n)
                    .flat_map(|i| (-n..=n).map(move |j| Vec2::new(i as f32, j as f32) * PART))
                    .filter(|p| p.length() <= r)
                    .collect()
            }
        };
        let spots = spots.into_iter().filter(|p| p.distance(base) >= ground::FROM_BASE);
        Search::new(parts(spots), rules.drones)
    }

    /// The part that drone `k` searches, by its number.
    pub fn part(&self, k: usize) -> Option<usize> {
        self.by.get(k).copied().flatten()
    }

    /// The point a drone flies to, to search part `i`.
    pub fn point(&self, i: usize) -> Vec2 {
        self.parts[i]
    }

    /// Has the team looked at part `i`?
    #[cfg(test)]
    pub fn looked(&self, i: usize) -> bool {
        self.looked[i]
    }

    /// The team's drones are at these points: the parts they are over are looked at. Once every
    /// part is, the search begins again (a tower is still to be found).
    pub fn look(&mut self, eyes: impl IntoIterator<Item = Vec2>) {
        for p in eyes {
            for (i, part) in self.parts.iter().enumerate() {
                if part.distance(p) <= LOOKED {
                    self.looked[i] = true;
                }
            }
        }
        if self.looked.iter().all(|&l| l) {
            self.looked.fill(false);
        }
        for by in &mut self.by {
            if by.is_some_and(|i| self.looked[i]) {
                *by = None;
            }
        }
    }

    /// The point drone `k`, at `at`, flies to, to search: its part if it has one, else the nearest
    /// part that no drone has looked at and none searches, and that `reach` says it can get to.
    pub fn assign(&mut self, k: usize, at: Vec2, reach: impl Fn(Vec2) -> bool) -> Option<Vec2> {
        if let Some(i) = self.by[k] {
            return Some(self.parts[i]);
        }
        let taken: Vec<usize> = self.by.iter().flatten().copied().collect();
        let i = (0..self.parts.len())
            .filter(|i| !self.looked[*i] && !taken.contains(i) && reach(self.parts[*i]))
            .min_by(|&a, &b| self.parts[a].distance(at).total_cmp(&self.parts[b].distance(at)))?;
        self.by[k] = Some(i);
        Some(self.parts[i])
    }

    /// Drone `k` searches no more (it has another order).
    pub fn release(&mut self, k: usize) {
        self.by[k] = None;
    }
}

/// The spots grouped into parts of [`PART`] m: each part's point is its spot nearest the middle
/// of its spots, so a drone flies to ground that has room for a tower.
fn parts(spots: impl IntoIterator<Item = Vec2>) -> Vec<Vec2> {
    let mut groups: std::collections::BTreeMap<(i32, i32), Vec<Vec2>> = Default::default();
    for p in spots {
        groups.entry(((p.x / PART).floor() as i32, (p.y / PART).floor() as i32)).or_default().push(p);
    }
    groups
        .into_values()
        .map(|g| {
            let mid = g.iter().copied().sum::<Vec2>() / g.len() as f32;
            g.into_iter().min_by(|a, b| a.distance(mid).total_cmp(&b.distance(mid))).expect("a spot")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Search {
        Search::new((0..6).map(|i| Vec2::new(200.0 * i as f32, 0.0)).collect(), 3)
    }

    #[test]
    fn each_drone_searches_the_nearest_part_no_other_drone_searches() {
        let mut s = line();
        let at = Vec2::new(-100.0, 0.0);
        let points: Vec<Vec2> = (0..3).map(|k| s.assign(k, at, |_| true).unwrap()).collect();
        assert_eq!(points, vec![Vec2::ZERO, Vec2::new(200.0, 0.0), Vec2::new(400.0, 0.0)]);
        assert_eq!((s.part(0), s.part(1), s.part(2)), (Some(0), Some(1), Some(2)));
    }

    #[test]
    fn a_drone_keeps_its_part_until_it_is_looked_at() {
        let mut s = line();
        s.assign(0, Vec2::ZERO, |_| true);
        assert_eq!(s.assign(0, Vec2::new(1000.0, 0.0), |_| true), Some(Vec2::ZERO));
        s.look([Vec2::new(30.0, 0.0)]);
        assert!(s.looked(0));
        assert_eq!(s.part(0), None);
        assert_eq!(s.assign(0, Vec2::ZERO, |_| true), Some(Vec2::new(200.0, 0.0)));
    }

    #[test]
    fn a_drone_is_not_sent_where_it_cannot_reach() {
        let mut s = line();
        let near = |p: Vec2| p.x < 300.0;
        assert!(s.assign(0, Vec2::new(1000.0, 0.0), near).is_some_and(|p| p.x < 300.0));
        assert!(s.assign(1, Vec2::new(1000.0, 0.0), near).is_some_and(|p| p.x < 300.0));
        assert_eq!(s.assign(2, Vec2::new(1000.0, 0.0), near), None);
    }

    #[test]
    fn once_every_part_is_looked_at_the_search_begins_again() {
        let mut s = line();
        s.look((0..5).map(|i| Vec2::new(200.0 * i as f32, 0.0)));
        assert!((0..5).all(|i| s.looked(i)) && !s.looked(5));
        s.look([Vec2::new(1000.0, 0.0)]);
        assert!((0..6).all(|i| !s.looked(i)));
    }

    #[test]
    fn the_parts_are_of_ground_that_has_room_for_a_tower() {
        let spots = [Vec2::new(10.0, 10.0), Vec2::new(20.0, 10.0), Vec2::new(140.0, 10.0), Vec2::new(400.0, 0.0)];
        let mut p = parts(spots);
        p.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(p, vec![Vec2::new(20.0, 10.0), Vec2::new(400.0, 0.0)]);
    }
}

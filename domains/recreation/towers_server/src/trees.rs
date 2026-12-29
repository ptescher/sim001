//! The forest as the flight model meets it: each tree is an obstacle (the flight model looks only at
//! those beside a plane, see [`Obstacles`]).

use recreation_towers::Map;
use recreation_towers::map::TreeSpot;
use simulation_physics::{Obstacle, Obstacles};

/// The obstacle a tree is to the flight model, as in the 3D view's world
/// (`visualization_world::terrain::obstacles`), standing on the ground at `ground` m.
fn obstacle(t: &TreeSpot, ground: f32) -> Obstacle {
    simulation_physics::tree::obstacle(crate::world::to_world(t.at, ground), t.height, t.conifer)
}

/// The trees of `map`, standing on its ground.
pub fn forest(map: &Map) -> Obstacles {
    Obstacles::new(map.trees().iter().map(|t| obstacle(t, map.ground_height(t.at))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use recreation_towers::{Map, Rules};

    /// The most any tree of the valley of Towers reaches up (m).
    const TALLEST: f32 = 45.0;

    #[test]
    fn a_plane_is_held_against_only_the_trees_round_it_and_none_when_high() {
        let map = Map::new(&Rules::default());
        let trees = map.trees();
        let forest = forest(&map);
        assert_eq!(forest.all().len(), trees.len());
        for t in trees.iter().step_by(50) {
            let near = forest.near(crate::world::to_world(t.at, 15.0), 0.5).count();
            assert!((1..200).contains(&near), "{near} trees");
        }
        assert!(forest.all().iter().all(|o| o.top < TALLEST), "no tree reaches 45 m");
    }

    #[test]
    fn no_tree_stands_in_a_lane_so_a_plane_flying_along_one_meets_none() {
        let map = Map::new(&Rules::default());
        let forest = forest(&map);
        // Along the middle of the mid lane from the Blue home tower to the centre.
        let mid = map.lanes.iter().find(|l| l.name == recreation_towers::map::LaneName::Mid).unwrap();
        for k in 0..43 {
            let at = mid.at(10.0 * k as f32);
            let p = crate::world::to_world(at, 12.0);
            assert!(
                forest.all().iter().all(|o| (o.pos.x - p.x).hypot(o.pos.z - p.z) > o.radius + 15.0),
                "a tree within 15 m of the plane at {at}"
            );
        }
    }

    #[test]
    fn in_the_alpine_valley_a_tree_stands_on_the_ground_and_a_plane_above_the_valley_s_trees_meets_none() {
        let map = Map::new(&Rules::alpine());
        let forest = forest(&map);
        let tree =
            map.trees().into_iter().max_by(|a, b| map.ground_height(a.at).total_cmp(&map.ground_height(b.at))).unwrap();
        let ground = map.ground_height(tree.at);
        assert!(ground > 5.0, "the highest tree stands on ground {ground} m up");
        let mut near = forest.near(crate::world::to_world(tree.at, ground + tree.height * 0.5), 0.5);
        let o = near.find(|o| (o.pos.x - crate::world::to_world(tree.at, 0.0).x).abs() < 0.01).unwrap();
        let drawn = if tree.conifer { 0.95 } else { 0.8 };
        assert!((o.top - (ground + tree.height * drawn)).abs() < 0.01, "top {} on ground {ground}", o.top);
        assert!((o.bottom - (ground - 1.0)).abs() < 0.01, "bottom {}", o.bottom);
        // Higher than any tree on its ground, a plane meets none.
        let p = crate::world::to_world(tree.at, ground + tree.height + 1.0);
        let mut around = forest.all().iter().filter(|o| (o.pos.x - p.x).hypot(o.pos.z - p.z) < 40.0);
        assert!(around.all(|o| o.top < p.y));
    }
}

//! The mountain's shade: where the low winter sun cannot reach, nothing casts a shadow anyone
//! could see.
//!
//! On a December afternoon the sun is 6 deg up behind the ridge and the whole town lies in the
//! mountain's shadow (`field::sun_dir`). A house, a lamp post or a walker standing wholly in that
//! shade throws its own shadow only onto ground the mountain already shades (every sun ray past
//! it has crossed the ridge first), so drawing it into the sun's shadow maps is work with nothing
//! to show for it, and the cascades draw the town twice over. [`ShadeMap`] says, for every spot
//! of the valley, how high the mountain's shade reaches there; [`shade_casters`] takes what stands
//! wholly below it out of the shadow maps (and puts what moves out of it back).

use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// How far below the shade's top a thing must stand to be taken out of the shadow maps (m): the
/// shadow maps' texels and filtering soften the shade's edge.
pub const MARGIN: f32 = 2.0;
/// The finest spacing a big thing's top is sampled at against the map (m).
const SAMPLE_EVERY: f32 = 12.0;

/// How high the mountain's shade reaches over a square grid: below `top` at a spot, the sun is
/// behind the ground.
#[derive(Resource, Clone)]
pub struct ShadeMap {
    /// The grid's first corner (x, z), its spacing and its size (points a side).
    pub origin: Vec2,
    pub cell: f32,
    pub n: usize,
    pub top: Vec<f32>,
}

impl ShadeMap {
    /// The shade cast by `heights` (an `n` x `n` grid, `cell` apart from `origin`, row by row along
    /// x) from the sun towards `sun`. The shade's top at a spot is the highest ground along the
    /// way to the sun, less the sun's climb over that distance; it is swept from the sun's side,
    /// each spot taking it from the spot two cells further towards the sun.
    pub fn build(heights: &[f32], n: usize, origin: Vec2, cell: f32, sun: Vec3) -> ShadeMap {
        let flat = Vec2::new(sun.x, sun.z);
        let len = flat.length();
        if len < 1e-4 || sun.y <= 0.0 {
            // The sun straight overhead shades nothing; under the horizon, everything.
            let top = vec![if sun.y <= 0.0 { f32::INFINITY } else { f32::NEG_INFINITY }; n * n];
            return ShadeMap { origin, cell, n, top };
        }
        let dir = flat / len;
        let climb = sun.y / len;
        let mut order: Vec<u32> = (0..(n * n) as u32).collect();
        let along = |k: u32| (k as usize % n) as f32 * dir.x + (k as usize / n) as f32 * dir.y;
        order.sort_by(|a, b| along(*b).total_cmp(&along(*a)));
        let mut map = ShadeMap { origin, cell, n, top: vec![f32::NEG_INFINITY; n * n] };
        let ground = ShadeMap { origin, cell, n, top: heights.to_vec() };
        let step = 2.0 * cell;
        for k in order {
            let p = origin + Vec2::new((k as usize % n) as f32, (k as usize / n) as f32) * cell;
            let mut top = f32::NEG_INFINITY;
            for t in [0.5 * step, step] {
                if let Some(h) = ground.sample(p + dir * t) {
                    top = top.max(h - climb * t);
                }
            }
            if let Some(h) = map.sample(p + dir * step) {
                top = top.max(h - climb * step);
            }
            map.top[k as usize] = top;
        }
        map
    }

    /// The value at (x, z), bilinear between the grid's points; none off the grid.
    pub fn sample(&self, p: Vec2) -> Option<f32> {
        let g = (p - self.origin) / self.cell;
        let last = (self.n - 1) as f32;
        if !(g.x >= 0.0 && g.y >= 0.0 && g.x <= last && g.y <= last) {
            return None;
        }
        let (i, j) = ((g.x as usize).min(self.n - 2), (g.y as usize).min(self.n - 2));
        let (fx, fz) = (g.x - i as f32, g.y - j as f32);
        let at = |i: usize, j: usize| self.top[j * self.n + i];
        let a = at(i, j) + (at(i + 1, j) - at(i, j)) * fx;
        let b = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * fx;
        Some(a + (b - a) * fz)
    }

    /// Whether the point is in the mountain's shade, by [`MARGIN`] at least.
    pub fn shaded(&self, p: Vec3) -> bool {
        self.sample(Vec2::new(p.x, p.z)).is_some_and(|top| p.y < top - MARGIN)
    }

    /// Whether all of the box from `lo` to `hi` (world) is in the shade: its top, sampled every
    /// [`SAMPLE_EVERY`] metres at most (what is under a shaded point is shaded too).
    pub fn box_shaded(&self, lo: Vec3, hi: Vec3) -> bool {
        let steps = |a: f32, b: f32| ((b - a) / SAMPLE_EVERY).ceil().clamp(1.0, 64.0) as usize;
        let (nx, nz) = (steps(lo.x, hi.x), steps(lo.z, hi.z));
        (0..=nz).all(|j| {
            (0..=nx).all(|i| {
                let x = lo.x + (hi.x - lo.x) * i as f32 / nx as f32;
                let z = lo.z + (hi.z - lo.z) * j as f32 / nz as f32;
                self.shaded(Vec3::new(x, hi.y, z))
            })
        })
    }
}

/// A shadow caster this module took out of the shadow maps, as standing in the shade.
#[derive(Component)]
pub struct InShade;

/// Takes the meshes standing wholly in the mountain's shade out of the sun's shadow maps, and
/// puts back those that move out of it. Once the map is there, only what has moved (or is new)
/// since the last frame is looked at again. The coarse terrain the sun's shadows are cast from
/// (on its own layer) and what never casts a shadow are left alone.
#[allow(clippy::type_complexity)]
pub fn shade_casters(
    mut commands: Commands,
    map: Option<Res<ShadeMap>>,
    casters: Query<
        (Entity, Ref<Aabb>, Ref<GlobalTransform>, Has<InShade>),
        (With<Mesh3d>, Without<RenderLayers>, Or<(Without<NotShadowCaster>, With<InShade>)>),
    >,
) {
    let Some(map) = map else { return };
    let all = map.is_added();
    for (e, aabb, at, was) in &casters {
        if !(all || at.is_changed() || aabb.is_changed()) {
            continue;
        }
        let (lo, hi) = world_box(&aabb, &at);
        // Indoors the lamps cast shadows too.
        let now = map.box_shaded(lo, hi) && !crate::clubhouse::indoors(0.5 * (lo + hi));
        if now && !was {
            commands.entity(e).try_insert((NotShadowCaster, InShade));
        } else if !now && was {
            commands.entity(e).try_remove::<(NotShadowCaster, InShade)>();
        }
    }
}

/// The world box round a mesh's local box.
pub fn world_box(aabb: &Aabb, at: &GlobalTransform) -> (Vec3, Vec3) {
    let (c, h) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
    let m = at.affine().matrix3;
    let centre = at.transform_point(c);
    let reach = m.x_axis.abs() * h.x + m.y_axis.abs() * h.y + m.z_axis.abs() * h.z;
    let reach = Vec3::from(reach);
    (centre - reach, centre + reach)
}

pub fn shade_plugin(app: &mut App) {
    app.add_systems(
        PostUpdate,
        shade_casters
            .after(bevy::camera::visibility::VisibilitySystems::CalculateBounds)
            .after(TransformSystems::Propagate)
            .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat valley floor at 0 with a wall `height` high along x = `wall` (towards +x is the sun).
    fn walled(height: f32, wall: f32) -> ShadeMap {
        let (n, cell, origin) = (101, 10.0, Vec2::splat(-500.0));
        let heights: Vec<f32> = (0..n * n)
            .map(|k| {
                let x = origin.x + (k % n) as f32 * cell;
                if (x - wall).abs() < 15.0 { height } else { 0.0 }
            })
            .collect();
        // 6 deg up, towards +x.
        let e = 6f32.to_radians();
        ShadeMap::build(&heights, n, origin, cell, Vec3::new(e.cos(), e.sin(), 0.0))
    }

    #[test]
    fn behind_a_wall_the_shade_reaches_up_to_the_suns_line() {
        let map = walled(100.0, 300.0);
        let tan = 6f32.to_radians().tan();
        // 300 m from the wall's foot (on the far side from the sun) the shade's top is the wall's
        // top less the sun's climb over those 300 m, within a cell's worth.
        let top = map.sample(Vec2::new(0.0, 0.0)).unwrap();
        let want = 100.0 - tan * (300.0 - 15.0);
        assert!((top - want).abs() < tan * 20.0 + 1.0, "{top} vs {want}");
        assert!(map.shaded(Vec3::new(0.0, 5.0, 0.0)));
        assert!(!map.shaded(Vec3::new(0.0, want + 1.0, 0.0)));
        // On the sun's side of the wall nothing is shaded.
        assert!(!map.shaded(Vec3::new(400.0, 0.5, 0.0)));
    }

    #[test]
    fn a_box_is_shaded_only_if_all_its_top_is() {
        let map = walled(60.0, 300.0);
        // Near the wall the shade is deep; far from it (towards -x) it thins to nothing.
        assert!(map.box_shaded(Vec3::new(150.0, 0.0, -20.0), Vec3::new(250.0, 10.0, 20.0)));
        assert!(!map.box_shaded(Vec3::new(-450.0, 0.0, -20.0), Vec3::new(250.0, 10.0, 20.0)));
        assert!(!map.box_shaded(Vec3::new(150.0, 0.0, -20.0), Vec3::new(250.0, 80.0, 20.0)));
    }

    #[test]
    fn the_world_box_follows_the_mesh() {
        let aabb = Aabb::from_min_max(Vec3::new(-1.0, 0.0, -2.0), Vec3::new(1.0, 3.0, 2.0));
        let at = GlobalTransform::from(
            Transform::from_xyz(10.0, 1.0, 0.0).with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
        );
        let (lo, hi) = world_box(&aabb, &at);
        assert!(lo.abs_diff_eq(Vec3::new(8.0, 1.0, -1.0), 1e-4) && hi.abs_diff_eq(Vec3::new(12.0, 4.0, 1.0), 1e-4));
    }

    #[test]
    fn on_a_december_afternoon_the_town_stands_in_the_mountains_shade() {
        use crate::terrain;
        // The coarse terrain the sun's shadows are cast from, at 20 m.
        let (half, cell) = (terrain::half_size(), 20.0);
        let n = (2.0 * half / cell) as usize + 1;
        let heights: Vec<f32> = (0..n * n)
            .map(|k| terrain::ground_height(-half + (k % n) as f32 * cell, -half + (k / n) as f32 * cell) - 1.5)
            .collect();
        let map = ShadeMap::build(&heights, n, Vec2::splat(-half), cell, crate::field::sun_at(true));
        let houses = terrain::buildings();
        let shaded = houses
            .iter()
            .filter(|b| {
                let r = b.size.x.max(b.size.z);
                let foot = Vec3::new(b.center.x, terrain::ground_height(b.center.x, b.center.z), b.center.z);
                map.box_shaded(foot - Vec3::new(r, 0.0, r), foot + Vec3::new(r, b.size.y + 8.0, r))
            })
            .count();
        assert!(shaded * 10 >= houses.len() * 9, "{shaded} of {} houses in the shade", houses.len());
        // In summer the sun is high and the town in the light.
        let summer = ShadeMap::build(&heights, n, Vec2::splat(-half), cell, crate::field::sun_at(false));
        let c = houses[0].center;
        assert!(!summer.shaded(Vec3::new(c.x, terrain::ground_height(c.x, c.z) + 1.0, c.z)));
    }
}

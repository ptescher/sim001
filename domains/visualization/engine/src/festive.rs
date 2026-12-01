//! The winter village dressed for the holidays (`--scene winter`): strings of lights along every
//! roof's eaves and verges, warm light in the windows (`field`), a tall tree hung with lights and a
//! star in the square, and lamp posts along the streets and round the square with garlands of
//! lights strung between them.
//!
//! A bulb is a small glowing octahedron. All the bulbs of a colour are one mesh, in the world's
//! frame (thousands of them, too small to be worth culling one house at a time), and none casts a
//! shadow.

use crate::mesh_util::{GeoBuilder, finish};
use crate::model::rt;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use visualization_world::village::{self, CENTRE, SQUARE_RADIUS, STREET_HALF_WIDTH};

/// The bulbs' colours: red, green, blue, amber, warm white, and the street trees' gold.
pub const COLOURS: [[f32; 3]; 6] =
    [[1.0, 0.04, 0.02], [0.04, 1.0, 0.08], [0.08, 0.22, 1.0], [1.0, 0.45, 0.04], [1.0, 0.72, 0.42], [1.0, 0.55, 0.16]];
const WARM: usize = 4;
/// The gold of the lights wrapped round the trees along the streets: bigger bulbs, so that a lit
/// tree glows from far off.
const GOLD: usize = 5;
const GOLD_BULB: f32 = 0.12;
/// Dimmer than the other bulbs, so that the trees stay gold instead of washing to white.
const GOLD_GLOW: f32 = 120.0;
/// A bulb's radius, and how far apart they hang along a string (m).
const BULB: f32 = 0.08;
const SPACING: f32 = 0.4;
/// How bright a bulb, a lantern and a lit room's window are, in the picture (Bevy's emissive is not
/// scaled by the camera's exposure): the snow in the mountain's shadow comes out at about 0.7, and
/// past 1 the picture rolls off to white, so a bulb is a white core with its colour round it.
const BULB_GLOW: f32 = 2000.0;
const LANTERN_GLOW: f32 = 800.0;
pub const WINDOW_GLOW: f32 = 8.0;
/// The colour of a lit room's light: lamps behind curtains.
pub const WINDOW_LIGHT: [f32; 3] = [1.0, 0.36, 0.07];
/// A lamp post every this many metres along a street, this tall (m).
const LAMP_EVERY: f32 = 30.0;
pub const LAMP_HEIGHT: f32 = 4.4;
/// The square's tree: its height, its foot's radius (m) and how many bulbs hang on it.
const TREE_HEIGHT: f32 = 14.0;
const TREE_RADIUS: f32 = 4.6;
const TREE_BULBS: usize = 520;
/// The bulbs on each tree along the streets.
const TREE_LIGHTS: usize = 160;

/// Whether the village is dressed: the winter scene, with a village.
pub fn festive() -> bool {
    crate::environment::winter() && village::village().is_some()
}

/// Where the bulbs hang, by colour.
#[derive(Default)]
pub struct Bulbs {
    pub at: [Vec<Vec3>; 6],
}

/// Which colours a string cycles through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    /// Red, green, blue and amber in turn.
    Many,
    /// Warm white only.
    Warm,
}

impl Bulbs {
    /// A string of bulbs from `a` to `b`, sagging `sag` metres in the middle.
    pub fn string(&mut self, a: Vec3, b: Vec3, sag: f32, palette: Palette) {
        let n = ((a.distance(b) / SPACING).round() as usize).max(1);
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let p = a.lerp(b, t) - Vec3::Y * sag * 4.0 * t * (1.0 - t);
            let c = match palette {
                Palette::Many => i % 4,
                Palette::Warm => WARM,
            };
            self.at[c].push(p);
        }
    }

    /// A house's lights: a string along each of its roof's `edges` (in its own frame, placed by
    /// `at`), just under the fascia. Some houses have coloured lights and some warm white, by `pick`.
    pub fn house(&mut self, edges: &[(Vec3, Vec3)], at: &Transform, pick: usize) {
        let palette = if pick.is_multiple_of(3) { Palette::Warm } else { Palette::Many };
        let down = Vec3::Y * (BULB + 0.03);
        for &(a, b) in edges {
            self.string(at.transform_point(a) - down, at.transform_point(b) - down, 0.06, palette);
        }
    }

    /// A tree wrapped in gold lights: bulbs all over its crown, an upright ellipsoid from a
    /// quarter of its height to its top.
    pub fn lit_tree(&mut self, t: &crate::terrain::Tree) {
        let (lo, hi) = (0.3 * t.height, t.height);
        let centre = t.pos + Vec3::Y * (lo + hi) / 2.0;
        let (rx, ry) = (0.24 * t.height, (hi - lo) / 2.0);
        let n = TREE_LIGHTS;
        for k in 0..n {
            // Evenly over the ellipsoid (a golden spiral), a little in or out.
            let f = (k as f32 + 0.5) / n as f32;
            let y = 1.0 - 2.0 * f;
            let r = (1.0 - y * y).sqrt();
            let a = k as f32 * 2.399_963;
            let depth = 0.8 + 0.2 * ((k * 7919) % 97) as f32 / 97.0;
            self.at[GOLD].push(centre + Vec3::new(a.cos() * r * rx, y * ry, a.sin() * r * rx) * depth);
        }
    }

    pub fn count(&self) -> usize {
        self.at.iter().map(Vec::len).sum()
    }
}

/// One mesh of octahedra, one round each point.
fn bulb_mesh(points: &[Vec3], r: f32) -> Mesh {
    let mut g = GeoBuilder::default();
    for &p in points {
        let v: Vec<u32> = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z]
            .iter()
            .map(|d| g.vert(p + *d * r, Vec2::ZERO))
            .collect();
        for (a, b) in [(0usize, 4usize), (4, 1), (1, 5), (5, 0)] {
            for c in [2usize, 3] {
                let out = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z];
                g.tri(v[a], v[b], v[c], out[a] + out[b] + out[c]);
            }
        }
    }
    g.build()
}

fn glow(materials: &mut Assets<StandardMaterial>, c: [f32; 3], glow: f32) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.05, 0.05),
        emissive: LinearRgba::rgb(c[0] * glow, c[1] * glow, c[2] * glow),
        perceptual_roughness: 0.4,
        ..default()
    })
}

/// The bulbs, a mesh for each colour.
pub fn spawn_bulbs(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    bulbs: &Bulbs,
) {
    for (i, (points, c)) in bulbs.at.iter().zip(COLOURS).enumerate() {
        if points.is_empty() {
            continue;
        }
        let (radius, bright) = if i == GOLD { (GOLD_BULB, GOLD_GLOW) } else { (BULB, BULB_GLOW) };
        let glow = glow(materials, c, bright);
        crate::model::spawn_tiled(
            commands,
            meshes,
            bulb_mesh(points, radius),
            &glow,
            (Name::new("holiday lights"), NotShadowCaster),
        );
    }
}

/// Where the lamp posts stand: in pairs across the streets in town, and round the square. Each is
/// its foot on the ground and the post it is strung to (the one across the street, or the next
/// round the square).
pub fn lamp_posts() -> Vec<(Vec3, usize)> {
    let Some(v) = village::village() else { return vec![] };
    let ground = |p: Vec2| Vec3::new(p.x, crate::terrain::ground_height(p.x, p.y), p.y);
    let clear = |p: Vec2| !village::indoors(p.x, p.y);
    let mut posts = vec![];
    // Round the square, just off the paving.
    let ring = 12;
    let first = posts.len();
    for k in 0..ring {
        let a = (k as f32 + 0.5) / ring as f32 * std::f32::consts::TAU;
        let p = CENTRE + Vec2::new(a.cos(), a.sin()) * (SQUARE_RADIUS + 1.5);
        posts.push((ground(p), first + (k + 1) % ring));
    }
    // Along the main and the cross street (not the road out to the field), as far as the houses go.
    for &(a, b) in &v.avenues {
        let dir = (b - a).normalize();
        let side = Vec2::new(-dir.y, dir.x) * (STREET_HALF_WIDTH + 1.2);
        let mut t = LAMP_EVERY / 2.0;
        while t < a.distance(b) {
            let mid = a + dir * t;
            t += LAMP_EVERY;
            let off_square = mid.distance(CENTRE) > SQUARE_RADIUS + 8.0;
            let in_town = mid.distance(CENTRE) < village::RADIUS - 20.0;
            let (l, r) = (mid + side, mid - side);
            if off_square && in_town && clear(l) && clear(r) {
                let i = posts.len();
                posts.push((ground(l), i + 1));
                posts.push((ground(r), i));
            }
        }
    }
    // Along the residential lanes, a post on alternate sides, each on its own (no garland).
    for lane in &v.lanes {
        let points = village::points_along(lane, 1.0);
        let mut k = 0;
        let mut t = LAMP_EVERY / 2.0;
        while (t as usize) < points.len() - 1 {
            let i = t as usize;
            let dir = (points[i + 1] - points[i]).normalize_or_zero();
            let side = if k % 2 == 0 { 1.0 } else { -1.0 };
            let p = points[i] + dir.perp() * side * (STREET_HALF_WIDTH + 1.2);
            t += LAMP_EVERY;
            k += 1;
            // Clear of the houses and of every other street (where the lane bends near one).
            if clear(p) && village::street(p.x, p.y) > STREET_HALF_WIDTH + 0.8 {
                posts.push((ground(p), posts.len()));
            }
        }
    }
    posts
}

/// The warm glow of a lantern.
pub fn lantern(materials: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    glow(materials, COLOURS[WARM], LANTERN_GLOW)
}

/// The lamp posts and their garlands, and the square's tree.
pub fn spawn_festive(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    bulbs: &mut Bulbs,
) {
    if !festive() {
        return;
    }
    let iron = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.06, 0.06),
        perceptual_roughness: 0.5,
        metallic: 0.6,
        ..default()
    });
    let lantern = glow(materials, COLOURS[WARM], LANTERN_GLOW);
    let post = meshes.add(finish(Cylinder::new(0.07, LAMP_HEIGHT).mesh().resolution(8).build()));
    let head = meshes.add(finish(Cuboid::new(0.32, 0.45, 0.32).mesh().build()));
    let cap = meshes.add(finish(Cone { radius: 0.3, height: 0.25 }.mesh().resolution(4).build()));
    let posts = lamp_posts();
    for (i, &(foot, to)) in posts.iter().enumerate() {
        commands.spawn(rt(post.clone(), iron.clone(), Transform::from_translation(foot + Vec3::Y * LAMP_HEIGHT / 2.0)));
        let top = foot + Vec3::Y * (LAMP_HEIGHT + 0.22);
        commands.spawn((rt(head.clone(), lantern.clone(), Transform::from_translation(top)), NotShadowCaster));
        commands.spawn(rt(cap.clone(), iron.clone(), Transform::from_translation(top + Vec3::Y * 0.35)));
        // Each garland once: from the post with the lower number.
        if i < to {
            let (a, b) = (foot + Vec3::Y * (LAMP_HEIGHT - 0.3), posts[to].0 + Vec3::Y * (LAMP_HEIGHT - 0.3));
            bulbs.string(a, b, 0.05 * a.distance(b), Palette::Many);
        }
    }
    spawn_tree(commands, meshes, materials, bulbs);
    // The trees along the streets near the square, wrapped in warm lights.
    for t in village::street_trees() {
        bulbs.lit_tree(&t);
    }
}

/// Where the square's tree stands.
pub fn tree_foot() -> Vec3 {
    Vec3::new(CENTRE.x, crate::terrain::ground_height(CENTRE.x, CENTRE.y), CENTRE.y)
}

/// The tree in the middle of the square: tiers of dark boughs on a trunk, bulbs all over it, and a
/// star on top.
fn spawn_tree(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    bulbs: &mut Bulbs,
) {
    let foot = tree_foot();
    let boughs = materials.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.10, 0.05),
        perceptual_roughness: 0.9,
        ..default()
    });
    let bark = materials.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.11, 0.06),
        perceptual_roughness: 0.9,
        ..default()
    });
    let trunk = meshes.add(finish(Cylinder::new(0.35, 2.0).mesh().resolution(10).build()));
    commands.spawn(rt(trunk, bark, Transform::from_translation(foot + Vec3::Y * 1.0)));
    // The boughs start this high, and the tree narrows from TREE_RADIUS there to a point at the top.
    let base = 1.2;
    let tiers = 7;
    for k in 0..tiers {
        let f = k as f32 / tiers as f32;
        let r = TREE_RADIUS * (1.0 - f) * 1.08;
        let h = (TREE_HEIGHT - base) / tiers as f32 * 2.0;
        let y = base + f * (TREE_HEIGHT - base) + h / 2.0;
        let tier = meshes.add(finish(Cone { radius: r, height: h }.mesh().resolution(20).build()));
        commands.spawn(rt(tier, boughs.clone(), Transform::from_translation(foot + Vec3::Y * y)));
    }
    // Bulbs spread evenly over the tree's cone: as many to a square metre at the foot as at the top.
    for k in 0..TREE_BULBS {
        let f = (k as f32 + 0.5) / TREE_BULBS as f32;
        let t = 1.0 - (1.0 - f).sqrt();
        let a = k as f32 * 2.399_963;
        let r = TREE_RADIUS * (1.0 - t) + 0.12;
        let p = foot + Vec3::new(a.cos() * r, base + t * (TREE_HEIGHT - base) - 0.3, a.sin() * r);
        bulbs.at[if k.is_multiple_of(3) { WARM } else { k % 4 }].push(p);
    }
    // The star: two flat five-pointed stars crossed, so it reads from every side.
    let star = meshes.add(star_mesh(0.75, 0.32));
    let gold = glow(materials, [1.0, 0.75, 0.3], BULB_GLOW);
    let top = foot + Vec3::Y * (TREE_HEIGHT + 0.55);
    for turn in [0.0, std::f32::consts::FRAC_PI_2] {
        commands.spawn((
            rt(star.clone(), gold.clone(), Transform::from_translation(top).with_rotation(Quat::from_rotation_y(turn))),
            NotShadowCaster,
        ));
    }
}

/// A five-pointed star in the x-y plane, `outer` to its points and `inner` to its notches, a
/// little thick, facing both ways.
fn star_mesh(outer: f32, inner: f32) -> Mesh {
    let mut g = GeoBuilder::default();
    let rim: Vec<Vec3> = (0..10)
        .map(|i| {
            let a = std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let r = if i % 2 == 0 { outer } else { inner };
            Vec3::new(a.cos() * r, a.sin() * r, 0.0)
        })
        .collect();
    for side in [-1.0f32, 1.0] {
        let c = g.vert(Vec3::Z * 0.08 * side, Vec2::ZERO);
        let ids: Vec<u32> = rim.iter().map(|p| g.vert(*p, Vec2::ZERO)).collect();
        for i in 0..10 {
            g.tri(c, ids[i], ids[(i + 1) % 10], Vec3::Z * side);
        }
    }
    g.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_hangs_a_bulb_every_few_centimetres_and_sags_in_the_middle() {
        let mut b = Bulbs::default();
        b.string(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), 0.5, Palette::Many);
        assert_eq!(b.count(), 26, "a bulb every {SPACING} m, both ends included");
        let all: Vec<Vec3> = b.at.iter().flatten().copied().collect();
        let low = all.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        assert!((low + 0.5).abs() < 0.01, "the middle hangs 0.5 m down ({low:.2})");
        for c in 0..4 {
            assert!(b.at[c].len() >= 6, "colour {c} has its share");
        }
        assert!(b.at[WARM].is_empty());
    }

    #[test]
    fn a_house_is_lit_along_its_roof() {
        let h = crate::building::house_with(Vec3::new(12.0, 8.0, 9.0), 42.0);
        assert_eq!(h.edges.len(), 6, "two eaves and four verges");
        let mut b = Bulbs::default();
        b.house(&h.edges, &Transform::from_xyz(100.0, 10.0, 0.0), 0);
        let all: Vec<Vec3> = b.at.iter().flatten().copied().collect();
        assert!(all.len() > 80, "{} bulbs", all.len());
        assert!(all.iter().all(|p| p.y < 14.0 && p.y > 6.0), "under the roof, above the ground floor");
        assert_eq!(b.at[WARM].len(), all.len(), "house 0 has warm white lights");
    }

    /// A tree along the street is wrapped in gold lights, all through its crown.
    #[test]
    fn a_street_tree_is_wrapped_in_warm_lights() {
        let tree =
            crate::terrain::Tree { pos: Vec3::new(10.0, 2.0, 5.0), height: 9.0, conifer: false, shade: 0, dead: false };
        let mut b = Bulbs::default();
        b.lit_tree(&tree);
        let warm = &b.at[GOLD];
        assert!(warm.len() >= 120, "{} bulbs", warm.len());
        assert_eq!(b.count(), warm.len(), "all gold");
        for p in warm {
            let up = p.y - tree.pos.y;
            assert!((0.25 * tree.height..=tree.height + 0.3).contains(&up), "a bulb {up:.1} m up");
            assert!(p.xz().distance(tree.pos.xz()) < 0.3 * tree.height, "a bulb out of the crown");
        }
    }

    #[test]
    fn the_star_points_up() {
        let m = star_mesh(1.0, 0.4);
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else {
            panic!()
        };
        let top = p.iter().map(|v| v[1]).fold(f32::MIN, f32::max);
        assert!((top - 1.0).abs() < 1e-5);
    }
}

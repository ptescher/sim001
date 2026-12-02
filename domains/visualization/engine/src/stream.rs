//! The mountain stream (`visualization_world::stream`): its water and its bridges. The world
//! cuts its channel into the ground and the terrain paints its stony banks; this draws the rest.
//!
//! In summer the water is a ribbon along the channel a little below its banks, its ripples
//! drifting down the stream (the material's UVs scroll along it, `flow`), with white water where
//! it comes down its cascades. It runs out at the lake's own level, where the lake's surface takes
//! over. In winter its banks are under snow and it shows from the air as a real mountain stream
//! does: a dark winding line of open water down its middle, shelf ice along its edges, and here
//! and there, where it runs slow, a snow bridge across it.
//!
//! The bridges: a stone road bridge with parapets, a timber track bridge with kerbs, timber
//! footbridges with handrails, and the railway's steel girder bridge on stone abutments (the
//! ballast and the track on it are the railway's); snow on their decks in winter.

use crate::mesh_util::{GeoBuilder, normal_map, texture};
use crate::model::rt;
use bevy::math::Affine2;
use bevy::prelude::*;
use std::f32::consts::TAU;
use visualization_world::stream::{self as course, Bridge, Carries, Node};
use visualization_world::terrain;

/// The water's texture repeats every this many metres down the stream.
pub const TILE: f32 = 6.0;
/// Vertices across the water.
const ACROSS: usize = 6;
/// The water's surface is drawn this far over the world's (m), clear of the bed.
const LIFT: f32 = 0.02;
/// Where the water falls faster than this (m per m) it is white.
pub const WHITE_WATER: f32 = 0.08;
/// In winter the snow lies this far over the water's level, where it has bridged it (m).
const SNOW_BRIDGE: f32 = 0.22;

/// A bridge's deck is drawn this far over its `deck` (m).
pub const DECK_UP: f32 = 0.06;

/// A material whose UVs flow down the stream, `speed` metres a second.
#[derive(Component)]
pub struct Flowing {
    mat: Handle<StandardMaterial>,
    speed: f32,
}

/// The nodes to draw water at: from the spring to just past the shore, where the lake's own
/// surface takes over.
pub fn wet_nodes(nodes: &[Node]) -> &[Node] {
    let shore = nodes.iter().position(|k| terrain::lake_factor(k.at.x, k.at.y) < 0.98).unwrap_or(nodes.len() - 1);
    &nodes[..(shore + 2).min(nodes.len())]
}

/// What covers the stream in winter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// Open water: it runs too fast to freeze.
    Open,
    /// Shelf ice grown out from the banks: grey, the snow blown off it.
    Ice,
    /// Snow lying on ice that has bridged the stream.
    Snow,
}

impl Cover {
    /// Its colour (linear) and how far over the water's level it lies (m).
    pub fn colour(self) -> [f32; 4] {
        match self {
            Cover::Open => [0.012, 0.016, 0.018, 1.0],
            Cover::Ice => [0.30, 0.36, 0.42, 1.0],
            Cover::Snow => [0.74, 0.78, 0.84, 1.0],
        }
    }

    fn lift(self) -> f32 {
        match self {
            Cover::Open => LIFT,
            Cover::Ice => LIFT + 0.04,
            Cover::Snow => SNOW_BRIDGE,
        }
    }
}

/// What covers the stream in winter at node `k` (`a` across it, -1 to 1): open water down its
/// middle, shelf ice at its edges (wider where it runs slow), and a snow bridge right across it in
/// a few slow stretches.
pub fn cover_in_winter(k: &Node, a: f32) -> Cover {
    let fast = (k.fall / WHITE_WATER).min(1.0);
    let calm = terrain::fbm(k.along / 22.0 + 3.0, 7.5, 2) - 0.3 * fast;
    if calm > 0.66 {
        return Cover::Snow;
    }
    // The shelf ice reaches in from the banks by a share of the width that wanders along it.
    let shelf = 0.55 + 0.4 * terrain::fbm(k.along / 9.0 - 4.0, 2.5, 2) - 0.35 * fast + 0.2 * calm;
    if a.abs() > 1.0 - shelf.clamp(0.1, 0.75) { Cover::Ice } else { Cover::Open }
}

/// A ribbon along `nodes`, `ACROSS` vertices across the water (a little wider: the banks hide its
/// edges), each at `height(node, across)`; its UVs run across (0 to 1 over a tile's width) and
/// down the stream (metres / `TILE`). Only the quads between nodes `keep` says to keep. Its
/// vertex colours are `colour(node, across)`.
pub fn ribbon(
    nodes: &[Node],
    height: impl Fn(&Node, f32) -> f32,
    keep: impl Fn(&Node, &Node) -> bool,
    colour: impl Fn(&Node, f32) -> [f32; 4],
) -> Option<Mesh> {
    let mut g = GeoBuilder::default();
    let mut colours = vec![];
    let mut rows: Vec<Vec<u32>> = vec![];
    for k in nodes {
        let side = k.dir.perp() * (k.half_width + 0.3);
        rows.push(
            (0..ACROSS)
                .map(|j| {
                    let a = 2.0 * j as f32 / (ACROSS - 1) as f32 - 1.0;
                    let p = k.at + side * a;
                    colours.push(colour(k, a));
                    let u = (a * 0.5 + 0.5) * 2.0 * (k.half_width + 0.3) / TILE;
                    g.vert(Vec3::new(p.x, height(k, a), p.y), Vec2::new(u, k.along / TILE))
                })
                .collect(),
        );
    }
    for i in 0..nodes.len().saturating_sub(1) {
        if !keep(&nodes[i], &nodes[i + 1]) {
            continue;
        }
        for j in 0..ACROSS - 1 {
            g.quad(rows[i][j], rows[i][j + 1], rows[i + 1][j + 1], rows[i + 1][j], Vec3::Y);
        }
    }
    if g.idx.is_empty() {
        return None;
    }
    let mut mesh = g.build();
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    Some(mesh)
}

/// Ripples running across the stream (their crests across it, close together along it), tiling.
fn ripples() -> Image {
    let waves: Vec<(f32, f32, f32, f32)> = (0..12)
        .map(|k| {
            let h = |j| terrain::hash_pub(k * 13 + j, 77 - k);
            let ky = 2.0 + (h(1) * 7.0).floor();
            let kx = (h(2) * 3.0).floor() - 1.0;
            (kx, ky, h(3) * TAU, 1.0 / ky)
        })
        .collect();
    normal_map(256, 9.0, move |u, v| {
        waves.iter().map(|&(kx, ky, ph, amp)| amp * (TAU * (kx * u + ky * v) + ph).sin()).sum::<f32>() * 0.004
    })
}

/// Value noise that tiles, `nx` cells across and `ny` along (u and v from 0 to 1).
fn tiling_noise(u: f32, v: f32, (nx, ny): (i32, i32), seed: i32) -> f32 {
    let (x, y) = (u * nx as f32, v * ny as f32);
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let h = |a: i32, b: i32| terrain::hash_pub(a.rem_euclid(nx) * 7 + seed, b.rem_euclid(ny) * 13 - seed);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let top = h(ix, iy) + (h(ix + 1, iy) - h(ix, iy)) * sx;
    let bottom = h(ix, iy + 1) + (h(ix + 1, iy + 1) - h(ix, iy + 1)) * sx;
    top + (bottom - top) * sy
}

/// White water: broken foam over dark water, its blobs drawn out down the stream, tiling.
fn foam() -> Image {
    texture(256, move |u, v| {
        // Stretched down the stream: fewer cells along (v) than across (u).
        let n = 0.55 * tiling_noise(u, v, (8, 4), 3)
            + 0.3 * tiling_noise(u, v, (16, 8), 11)
            + 0.15 * tiling_noise(u, v, (48, 24), 29);
        let white = terrain::smoothstep(0.42, 0.6, n);
        let water = [0.03, 0.045, 0.04];
        let spray = [0.72, 0.75, 0.76];
        [0, 1, 2].map(|i| water[i] + (spray[i] - water[i]) * white)
    })
}

/// Spawns the stream's water and its bridges.
pub fn spawn_stream(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let Some(s) = course::stream() else { return };
    let nodes = wet_nodes(&s.nodes);
    let winter = crate::environment::winter();
    let all = |_: &Node, _: &Node| true;
    if winter {
        // Open water down its middle, ice at its edges, snow bridges here and there.
        let mesh =
            ribbon(nodes, |k, a| k.surface + cover_in_winter(k, a).lift(), all, |k, a| cover_in_winter(k, a).colour());
        let mat = materials.add(StandardMaterial { perceptual_roughness: 0.4, reflectance: 0.3, ..default() });
        if let Some(mesh) = mesh {
            commands.spawn(rt(meshes.add(mesh), mat, Transform::IDENTITY));
        }
    } else {
        let normals = images.add(ripples());
        let water = materials.add(StandardMaterial {
            base_color: Color::linear_rgb(0.030, 0.038, 0.026),
            perceptual_roughness: 0.06,
            reflectance: 0.5,
            normal_map_texture: Some(normals.clone()),
            ..default()
        });
        let calm = ribbon(nodes, |k, _| k.surface + LIFT, all, |_, _| [1.0; 4]);
        if let Some(mesh) = calm {
            commands
                .spawn((Flowing { mat: water.clone(), speed: 0.6 }, rt(meshes.add(mesh), water, Transform::IDENTITY)));
        }
        let white = materials.add(StandardMaterial {
            base_color_texture: Some(images.add(foam())),
            perceptual_roughness: 0.35,
            reflectance: 0.3,
            normal_map_texture: Some(normals),
            ..default()
        });
        let falls =
            ribbon(nodes, |k, _| k.surface + LIFT * 2.0, |a, b| a.fall.max(b.fall) > WHITE_WATER, |_, _| [1.0; 4]);
        if let Some(mesh) = falls {
            commands
                .spawn((Flowing { mat: white.clone(), speed: 1.6 }, rt(meshes.add(mesh), white, Transform::IDENTITY)));
        }
    }
    spawn_bridges(commands, meshes, materials, images, course::bridges(), winter);
}

/// The water flows: its ripples and foam drift down the stream.
pub fn flow(time: Res<Time>, flowing: Query<&Flowing>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let t = time.elapsed_secs();
    for f in &flowing {
        if let Some(mut m) = materials.get_mut(&f.mat) {
            m.uv_transform = Affine2::from_translation(Vec2::new(0.0, -(t * f.speed / TILE).fract()));
        }
    }
}

/// A box in a bridge's frame: its middle `at` (metres along the bridge, up from its deck, across
/// it), half its size (along, up, across).
struct Frame {
    origin: Vec3,
    along: Vec3,
    across: Vec3,
}

impl Frame {
    fn of(b: &Bridge) -> Frame {
        let along = Vec3::new(b.along.x, 0.0, b.along.y);
        Frame { origin: Vec3::new(b.at.x, b.deck, b.at.y), along, across: Vec3::Y.cross(along).normalize() }
    }

    fn point(&self, p: Vec3) -> Vec3 {
        self.origin + self.along * p.x + Vec3::Y * p.y + self.across * p.z
    }

    /// A box, its UVs in metres / `tile` on each face.
    fn block(&self, g: &mut GeoBuilder, at: Vec3, half: Vec3, tile: f32) {
        let centre = self.point(at);
        let axes = [self.along * half.x, Vec3::Y * half.y, self.across * half.z];
        for (n, (u, v)) in [(0, (1, 2)), (1, (0, 2)), (2, (0, 1))] {
            for sign in [-1.0f32, 1.0] {
                let normal = axes[n] * sign;
                let corner = |a: f32, b: f32| centre + normal + axes[u] * a + axes[v] * b;
                let (lu, lv) = (axes[u].length() * 2.0 / tile, axes[v].length() * 2.0 / tile);
                let q = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                    .map(|(a, b)| g.vert(corner(a, b), Vec2::new((a * 0.5 + 0.5) * lu, (b * 0.5 + 0.5) * lv)));
                g.quad(q[0], q[1], q[2], q[3], normal);
            }
        }
    }
}

/// The meshes of the bridges: (stone, timber, snow on the decks, steel).
pub fn bridge_meshes(bridges: &[Bridge], winter: bool) -> (GeoBuilder, GeoBuilder, GeoBuilder, GeoBuilder) {
    let (mut stone, mut timber, mut snow) = (GeoBuilder::default(), GeoBuilder::default(), GeoBuilder::default());
    let mut steel = GeoBuilder::default();
    for b in bridges {
        let f = Frame::of(b);
        let (l, w) = (b.span / 2.0, b.width / 2.0);
        // The deck stands a hand over the road at its ends, so the road runs up onto it.
        let top = DECK_UP;
        match b.carries {
            Carries::Rail => {
                // Two plate girders under a steel trough that holds the ballast, its sides up past
                // the ballast's edge, a walkway with a railing either side, on stone abutments
                // that reach down into the banks.
                for side in [-1.0f32, 1.0] {
                    let z = side * 1.05;
                    f.block(&mut steel, Vec3::new(0.0, -0.75, z), Vec3::new(l, 0.6, 0.03), 1.0);
                    for y in [-1.33, -0.17] {
                        f.block(&mut steel, Vec3::new(0.0, y, z), Vec3::new(l, 0.04, 0.22), 1.0);
                    }
                    // Stiffeners on the webs.
                    let n = (b.span / 1.5).ceil() as i32;
                    for k in 1..n {
                        let x = -l + b.span * k as f32 / n as f32;
                        f.block(&mut steel, Vec3::new(x, -0.75, z + side * 0.06), Vec3::new(0.02, 0.55, 0.06), 1.0);
                    }
                    f.block(&mut steel, Vec3::new(0.0, 0.0, side * (w - 0.04)), Vec3::new(l, 0.55, 0.04), 1.0);
                    f.block(&mut steel, Vec3::new(0.0, -0.08, side * (w + 0.35)), Vec3::new(l, 0.04, 0.4), 1.0);
                    for r in [1.05f32, 0.6] {
                        f.block(&mut steel, Vec3::new(0.0, r, side * (w + 0.72)), Vec3::new(l, 0.025, 0.025), 1.0);
                    }
                    let posts = (b.span / 2.0).ceil() as i32;
                    for k in 0..=posts {
                        let x = (-l + b.span * k as f32 / posts as f32).clamp(-l + 0.05, l - 0.05);
                        f.block(&mut steel, Vec3::new(x, 0.5, side * (w + 0.72)), Vec3::new(0.025, 0.55, 0.025), 1.0);
                    }
                }
                f.block(&mut steel, Vec3::new(0.0, -0.1, 0.0), Vec3::new(l, 0.06, w), 1.0);
                for end in [-1.0, 1.0] {
                    f.block(&mut stone, Vec3::new(end * (l + 0.2), -2.2, 0.0), Vec3::new(1.0, 2.0, w + 1.0), 2.0);
                }
            }
            Carries::Road => {
                // A stone slab between abutments, with parapets along its sides.
                f.block(&mut stone, Vec3::new(0.0, top - 0.3, 0.0), Vec3::new(l, 0.3, w), 2.0);
                for side in [-1.0, 1.0] {
                    f.block(&mut stone, Vec3::new(0.0, top + 0.4, side * (w + 0.2)), Vec3::new(l, 0.4, 0.2), 2.0);
                }
                for end in [-1.0, 1.0] {
                    f.block(&mut stone, Vec3::new(end * (l - 0.6), top - 1.6, 0.0), Vec3::new(0.6, 1.0, w + 0.4), 2.0);
                }
            }
            Carries::Track | Carries::Path => {
                // Planks across two or three logs, on sills at the ends.
                let foot = b.carries == Carries::Path;
                f.block(&mut timber, Vec3::new(0.0, top - 0.06, 0.0), Vec3::new(l, 0.06, w), 1.0);
                let logs: &[f32] = if foot { &[-0.6, 0.6] } else { &[-0.75, 0.0, 0.75] };
                for &a in logs {
                    f.block(&mut timber, Vec3::new(0.0, top - 0.26, a * w), Vec3::new(l, 0.14, 0.14), 1.0);
                }
                for end in [-1.0, 1.0] {
                    f.block(&mut stone, Vec3::new(end * (l - 0.4), top - 0.7, 0.0), Vec3::new(0.4, 0.35, w), 2.0);
                }
                // Handrails on a footbridge, kerbs for the wheels on a track's.
                let (post_h, rails): (f32, &[f32]) = if foot { (1.0, &[0.95, 0.5]) } else { (0.0, &[0.1]) };
                for side in [-1.0, 1.0] {
                    let z = side * (w - 0.06);
                    for &r in rails {
                        f.block(&mut timber, Vec3::new(0.0, top + r, z), Vec3::new(l, 0.05, 0.05), 1.0);
                    }
                    if post_h > 0.0 {
                        let n = (b.span / 1.6).ceil() as i32;
                        for i in 0..=n {
                            let x = -l + b.span * i as f32 / n as f32;
                            let x = x.clamp(-l + 0.06, l - 0.06);
                            f.block(
                                &mut timber,
                                Vec3::new(x, top + post_h / 2.0, z),
                                Vec3::new(0.05, post_h / 2.0, 0.05),
                                1.0,
                            );
                        }
                    }
                }
            }
        }
        if winter && b.carries != Carries::Rail {
            f.block(&mut snow, Vec3::new(0.0, top + 0.04, 0.0), Vec3::new(l - 0.1, 0.04, w - 0.12), 2.0);
        }
        if winter && b.carries == Carries::Rail {
            for side in [-1.0f32, 1.0] {
                f.block(&mut snow, Vec3::new(0.0, -0.01, side * (w + 0.35)), Vec3::new(l, 0.04, 0.38), 2.0);
            }
        }
    }
    (stone, timber, snow, steel)
}

fn spawn_bridges(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    bridges: &[Bridge],
    winter: bool,
) {
    let (stone, timber, snow, steel) = bridge_meshes(bridges, winter);
    let stone_tex = images.add(texture(256, |u, v| crate::building::stone_albedo(u * 2.0, (1.0 - v) * 2.0)));
    let planks = images.add(texture(256, |u, v| {
        let board = (v * 5.0).fract();
        let seam = if board < 0.06 { 0.5 } else { 1.0 };
        let grain = 0.8 + 0.3 * terrain::fbm(u * 30.0, v * 3.0, 3);
        [0.16 * seam * grain, 0.10 * seam * grain, 0.055 * seam * grain]
    }));
    let parts = [
        (stone, StandardMaterial { base_color_texture: Some(stone_tex), perceptual_roughness: 0.9, ..default() }),
        (timber, StandardMaterial { base_color_texture: Some(planks), perceptual_roughness: 0.85, ..default() }),
        (snow, StandardMaterial { base_color: Color::srgb(0.9, 0.92, 0.95), perceptual_roughness: 0.7, ..default() }),
        (
            steel,
            StandardMaterial {
                base_color: Color::srgb(0.17, 0.2, 0.2),
                perceptual_roughness: 0.6,
                metallic: 0.5,
                ..default()
            },
        ),
    ];
    for (g, mat) in parts {
        if !g.idx.is_empty() {
            commands.spawn(rt(meshes.add(g.build()), materials.add(mat), Transform::IDENTITY));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn positions(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|&p| Vec3::from(p)).collect(),
            _ => vec![],
        }
    }

    fn uvs(m: &Mesh) -> Vec<Vec2> {
        match m.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(p)) => p.iter().map(|&p| Vec2::from(p)).collect(),
            _ => vec![],
        }
    }

    fn nodes() -> &'static [Node] {
        wet_nodes(&course::stream().expect("the valley has its stream").nodes)
    }

    /// The water lies along the channel just over the water's level, under its banks, and its
    /// texture runs down the stream (so scrolling it shows the way the water flows). It runs out
    /// at the lake's level.
    #[test]
    fn the_water_runs_down_its_channel_into_the_lake() {
        let n = nodes();
        let m = ribbon(n, |k, _| k.surface + LIFT, |_, _| true, |_, _| [1.0; 4]).unwrap();
        let (p, uv) = (positions(&m), uvs(&m));
        assert_eq!(p.len(), n.len() * ACROSS);
        for (i, k) in n.iter().enumerate() {
            for j in 0..ACROSS {
                let q = p[i * ACROSS + j];
                assert!((q.y - k.surface - LIFT).abs() < 1e-4);
                // (Over the land's lowest beside it where the stream has built up its banks.)
                let g = terrain::ground_height(k.at.x + (q.x - k.at.x) * 2.5, k.at.y + (q.z - k.at.y) * 2.5);
                let lake = terrain::lake_factor(k.at.x, k.at.y) < 1.5;
                assert!(lake || q.y < g.max(k.bank + 1.0), "over the banks at {q}");
            }
            if i > 0 {
                assert!(uv[i * ACROSS].y > uv[(i - 1) * ACROSS].y, "the texture runs down the stream");
            }
        }
        let last = n.last().unwrap();
        assert!((last.surface - terrain::WATER_LEVEL).abs() < 1e-4, "it ends at the lake's level");
        assert!(terrain::lake_factor(last.at.x, last.at.y) < 1.0, "it ends in the lake");
    }

    /// White water where it comes down its cascades, and only there.
    #[test]
    fn white_water_at_the_cascades() {
        let n = nodes();
        let m = ribbon(n, |k, _| k.surface, |a, b| a.fall.max(b.fall) > WHITE_WATER, |_, _| [1.0; 4]).unwrap();
        let quads = m.indices().unwrap().len() / 6;
        let all = (n.len() - 1) * (ACROSS - 1);
        assert!(quads > 20 && quads < all / 2, "{quads} of {all} quads are white water");
    }

    fn lum(c: [f32; 4]) -> f32 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// In winter it is a dark winding line of open water down its middle, with shelf ice at its
    /// edges and a few snow bridges across it: from the air it is much darker than the snow round
    /// it, as a real winter stream is.
    #[test]
    fn in_winter_it_is_a_dark_line_of_open_water_with_ice_at_its_edges() {
        let n = nodes();
        let share = |a: f32, c: Cover| n.iter().filter(|k| cover_in_winter(k, a) == c).count() as f32 / n.len() as f32;
        let open = share(0.0, Cover::Open);
        assert!(open > 0.75, "{:.0}% of its middle is open", open * 100.0);
        let bridged = share(0.0, Cover::Snow);
        assert!(bridged > 0.03 && bridged < 0.2, "{:.0}% of it is snowed over", bridged * 100.0);
        let edge_ice = share(1.0, Cover::Ice) + share(1.0, Cover::Snow);
        assert!(edge_ice > 0.8, "{:.0}% of its edges are ice", edge_ice * 100.0);
        // Ice darker than the snow and paler than the water.
        let (water, ice, snow) = (lum(Cover::Open.colour()), lum(Cover::Ice.colour()), lum(Cover::Snow.colour()));
        assert!(water < 0.05 && water < ice && ice < 0.7 * snow, "{water} {ice} {snow}");
        // Seen from above, across its width, it is far darker than the snow on its banks.
        let mean = n
            .iter()
            .flat_map(|k| {
                (0..ACROSS).map(move |j| lum(cover_in_winter(k, 2.0 * j as f32 / (ACROSS - 1) as f32 - 1.0).colour()))
            })
            .sum::<f32>()
            / (n.len() * ACROSS) as f32;
        assert!(mean < 0.45 * snow, "the stream's mean albedo {mean} against the snow's {snow}");
    }

    /// The bridges' decks are at their roads' level, and in winter snow lies on them.
    #[test]
    fn the_bridges_stand_at_their_decks() {
        let bridges = course::bridges();
        assert!(!bridges.is_empty());
        let (stone, timber, snow, steel) = bridge_meshes(bridges, true);
        assert!(!stone.idx.is_empty() && !timber.idx.is_empty() && !snow.idx.is_empty() && !steel.idx.is_empty());
        for b in bridges {
            let near = |p: &Vec3| Vec2::new(p.x, p.z).distance(b.at) < b.span / 2.0 + 1.5;
            let all = timber.pos.iter().chain(&stone.pos).chain(&steel.pos);
            let top = all.filter(|p| near(p)).map(|p| p.y).fold(f32::MIN, f32::max);
            assert!(top > b.deck && top < b.deck + 1.3, "the bridge at {} tops out at {top}", b.at);
        }
        // The railway's girders hang under its deck, clear of the water.
        let rail = bridges.iter().find(|b| b.carries == Carries::Rail).expect("the railway's bridge");
        let low = steel.pos.iter().filter(|p| Vec2::new(p.x, p.z).distance(rail.at) < rail.span / 2.0).map(|p| p.y);
        let low = low.fold(f32::MAX, f32::min);
        let (_, n) = course::stream().unwrap().nearest(rail.at).unwrap();
        assert!(
            low < rail.deck - 1.0 && low > n.surface + 0.5,
            "the girders' foot {low:.1} over water at {:.1}",
            n.surface
        );
    }
}

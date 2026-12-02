//! The town's rooftops: chimneys on its chalets and lodges, smoke rising from them, and in winter
//! icicles along the eaves.

use crate::building::{FLAT_ABOVE, MIN_EAVES, OVERHANG, PITCH};
use crate::camera::{MainCamera, ParkedFrom};
use crate::mesh_util::GeoBuilder;
use crate::model::rt;
use crate::terrain::{Building, Look, Roof, fbm, hash_pub};
use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// The share of chalets with a chimney (every lodge has one or two).
const CHALETS_WITH: f32 = 0.85;
/// The gap under a chimney's cap, where the smoke comes out (m).
const CAP_GAP: f32 = 0.2;
/// An icicle every this many metres along an eave, where they hang thick (m).
const ICICLE_EVERY: f32 = 0.13;
/// The chimney's stone texture covers this many metres.
const STONE_TILE: f32 = 2.0;
/// A puff's life (s), and how many puffs a chimney has in the air at once.
pub const LIFE: f32 = 11.0;
const PUFFS: usize = 10;
/// The breeze that carries the smoke (m/s): gentle, down the valley.
const WIND: Vec3 = Vec3::new(0.45, 0.0, 0.22);
/// The smoke's colour (sRGB: wood smoke, a light blue-grey, so it shows against the snow under it
/// as well as the sky behind it without darkening the town) and how opaque its thickest puff is;
/// how many steps of alpha it fades in.
const SMOKE: [f32; 3] = [0.64, 0.68, 0.75];
const SMOKE_ALPHA: f32 = 0.9;
const SMOKE_LEVELS: usize = 12;
/// A little light of its own, on the picture's scale (lit from below by the town).
const SMOKE_GLOW: [f32; 3] = [0.03, 0.03, 0.035];

/// A roof's shape, as `building::house_look` builds it, in the house's frame.
#[derive(Clone, Copy, Debug)]
pub struct RoofShape {
    /// Whether the ridge runs along x (else along z).
    pub along_x: bool,
    /// Half the walls' length along the ridge, and half their depth across it (m).
    pub la: f32,
    pub lc: f32,
    /// How far the roof reaches across the ridge, to the eaves (m).
    pub rc: f32,
    /// The ridge's height, and the roof's top at the eaves (m, house frame).
    pub top: f32,
    pub low: f32,
    pub flat: bool,
}

pub struct Chimney {
    /// Where the house stands.
    pub at: Transform,
    /// The stack's box in the house's frame.
    pub lo: Vec3,
    pub hi: Vec3,
    /// Stone (else rendered).
    pub stone: bool,
}

/// An icicle: hanging from `top` (world), `length` long, `radius` at its root (m).
pub struct Icicle {
    pub top: Vec3,
    pub length: f32,
    pub radius: f32,
}

/// One puff of smoke, `f` of the way through its life: where it is from the chimney's mouth,
/// how big it is and how opaque.
pub struct Puff {
    pub offset: Vec3,
    pub size: f32,
    pub alpha: f32,
}

impl RoofShape {
    pub fn of(size: Vec3, pitch: f32) -> Self {
        let top = size.y / 2.0;
        let along_x = size.x >= size.z;
        let (la, lc) = if along_x { (size.x / 2.0, size.z / 2.0) } else { (size.z / 2.0, size.x / 2.0) };
        let flat = 2.0 * lc > FLAT_ABOVE;
        let slope = pitch.to_radians().tan();
        let rise = if flat { 0.3 } else { (lc * slope).min(size.y - MIN_EAVES.min(size.y)).max(0.0) };
        let low = if flat { top } else { top - rise - OVERHANG * slope };
        RoofShape { along_x, la, lc, rc: lc + OVERHANG, top, low, flat }
    }

    /// The roof's top surface at `c` across the ridge (house frame).
    pub fn surface(&self, c: f32) -> f32 {
        if self.flat { self.top } else { self.top - (self.top - self.low) * c.abs() / self.rc }
    }

    pub fn at(&self, a: f32, y: f32, c: f32) -> Vec3 {
        if self.along_x { Vec3::new(a, y, c) } else { Vec3::new(c, y, a) }
    }

    /// The eaves, under the fascia (`thick` the roof's slab), in the house frame: the level edges
    /// of `building::House::edges`, in the same order.
    pub fn eaves(&self, thick: f32) -> Vec<(Vec3, Vec3)> {
        let (ra, rc) = (self.la + OVERHANG, self.rc);
        if self.flat {
            let y = self.top - thick;
            let c = [self.at(-ra, y, -rc), self.at(ra, y, -rc), self.at(ra, y, rc), self.at(-ra, y, rc)];
            (0..4).map(|i| (c[i], c[(i + 1) % 4])).collect()
        } else {
            let y = self.low - thick;
            [-1.0f32, 1.0].iter().map(|s| (self.at(-ra, y, s * rc), self.at(ra, y, s * rc))).collect()
        }
    }
}

/// A building's pitch, if it has a roof this module dresses.
pub fn pitch_of(b: &Building) -> Option<f32> {
    match b.roof {
        Roof::Other => None,
        Roof::Auto => Some(PITCH),
        Roof::Gable(p) => Some(p),
    }
}

fn rnd(i: usize, k: i32) -> f32 {
    hash_pub(i as i32 * 7919 + 101, k * 104_729 + 7)
}

fn placed(b: &Building) -> Transform {
    Transform::from_translation(b.center).with_rotation(Quat::from_rotation_y(b.yaw))
}

/// The chimneys on building `b`, the `i`th: one on most chalets, two on a long lodge; none on a
/// plain building (a church, a hangar).
pub fn chimneys(b: &Building, i: usize) -> Vec<Chimney> {
    let Some(pitch) = pitch_of(b) else { return vec![] };
    let roof = RoofShape::of(b.size, pitch);
    let lodge = b.look == Look::Lodge;
    let n = match b.look {
        Look::Plain => 0,
        Look::Lodge if roof.la > 8.0 => 2,
        Look::Lodge => 1,
        Look::Chalet => usize::from(rnd(i, 1) < CHALETS_WITH),
    };
    // Half its width along the ridge and across it (m).
    let (wa, wc) = if lodge { (0.5, 0.42) } else { (0.36, 0.36) };
    let side = if rnd(i, 2) < 0.5 { -1.0 } else { 1.0 };
    let reach_a = (roof.la - wa - 0.6).max(0.0);
    let reach_c = (roof.lc - wc - 0.8).max(0.0);
    (0..n)
        .map(|k| {
            let a = if n == 2 {
                (if k == 0 { -1.0 } else { 1.0 }) * roof.la * (0.4 + 0.15 * rnd(i, 3 + k as i32))
            } else {
                side * roof.la * (0.1 + 0.4 * rnd(i, 3))
            }
            .clamp(-reach_a, reach_a);
            let off = if roof.flat { 1.0 + 2.0 * rnd(i, 5) } else { wc + 0.15 + 0.9 * rnd(i, 5 + k as i32) };
            let c = (side * if k == 1 { -1.0 } else { 1.0 } * off).clamp(-reach_c, reach_c);
            // Its foot under the roof all round; its top a little over the ridge.
            let foot = roof.surface(c.abs() + wc) - 0.35;
            let top = roof.top + if roof.flat { 1.1 } else { 0.6 } + 0.45 * rnd(i, 7 + k as i32);
            let lo = roof.at(a - wa, foot, c - wc);
            let hi = roof.at(a + wa, top, c + wc);
            let stone = rnd(i, 9 + k as i32) < if lodge { 0.4 } else { 0.7 };
            Chimney { at: placed(b), lo: lo.min(hi), hi: lo.max(hi), stone }
        })
        .collect()
}

impl Chimney {
    /// Where its smoke comes out (world): under its cap.
    pub fn mouth(&self) -> Vec3 {
        let m = (self.lo + self.hi) / 2.0;
        self.at.transform_point(Vec3::new(m.x, self.hi.y + CAP_GAP * 0.6, m.z))
    }
}

/// The icicles along `b`'s eaves (`thick` the snow on its roof): rows of them, thick in some
/// stretches and bare in others; a few houses and eaves have none.
pub fn icicles(b: &Building, i: usize, thick: f32) -> Vec<Icicle> {
    let Some(pitch) = pitch_of(b) else { return vec![] };
    if rnd(i, 11) < 0.12 {
        return vec![];
    }
    let roof = RoofShape::of(b.size, pitch);
    let at = placed(b);
    let mut out = vec![];
    for (e, (p0, p1)) in roof.eaves(thick).into_iter().enumerate() {
        if rnd(i, 20 + e as i32) < 0.15 {
            continue;
        }
        // In, under the fascia, towards the ridge.
        let mid = (p0 + p1) / 2.0;
        let inward = -Vec3::new(mid.x, 0.0, mid.z).normalize_or_zero() * 0.06;
        let len = p0.distance(p1);
        let n = (len / ICICLE_EVERY) as usize;
        for j in 0..n {
            let along = (j as f32 + 0.5) * len / n as f32;
            let density = fbm(along * 0.4 + e as f32 * 17.0, i as f32 * 1.7 + 3.0, 2);
            let keep = ((density - 0.35) / 0.3).clamp(0.08, 1.0);
            let h = |k: i32| hash_pub((i * 1000 + e * 300 + j) as i32, k);
            if h(1) > keep {
                continue;
            }
            let length = (0.05 + 0.6 * h(2).powi(2)) * (0.5 + density);
            let radius = 0.016 + 0.05 * (length / 0.7).min(1.0);
            let t = ((along + (h(3) - 0.5) * 0.05) / len).clamp(0.0, 1.0);
            let top = at.transform_point(p0.lerp(p1, t) + inward);
            out.push(Icicle { top, length, radius });
        }
    }
    out
}

/// One puff `f` (0 to 1) of the way through its life, `seed` its own, `wind` the breeze (m/s).
pub fn puff(f: f32, seed: f32, wind: Vec3) -> Puff {
    let f = f.clamp(0.0, 1.0);
    let rise = 0.2 + 12.5 * f.powf(0.7);
    // It drifts faster as it climbs out of the roofs' lee.
    let drift = wind * (LIFE * f) * (0.5 + 0.9 * f);
    let w = seed * std::f32::consts::TAU;
    let wobble = Vec3::new((f * 5.0 + w).sin(), 0.0, (f * 4.0 + 2.0 * w).cos()) * 0.35 * f;
    // It billows out into a broad cloud, thick by the chimney, still a soft plume halfway, and
    // thinning as it spreads until it is all but clear high over the roofs.
    let size = 1.2 + 8.5 * f.powf(0.85) * (0.85 + 0.3 * seed);
    let x = (f / 0.08).min(1.0);
    let alpha = (1.7 * x * x * (3.0 - 2.0 * x) * (1.0 - f).powf(1.3)).min(1.0);
    Puff { offset: Vec3::Y * rise + drift + wobble, size, alpha }
}

/// How much smoke chimney `i` puts out, 0 for none: most fires are lit on a winter evening, about
/// a quarter of them stoked and smoking clearly, the rest burning low in faint wisps; a rare stove
/// on a summer day.
pub fn smoke_strength(i: usize, winter: bool) -> f32 {
    let h = rnd(i, 31);
    match (winter, h) {
        (true, h) if h < 0.25 => 0.9 + 0.1 * rnd(i, 32),
        (true, h) if h < 0.7 => 0.3 + 0.15 * rnd(i, 32),
        (false, h) if h < 0.1 => 0.3,
        _ => 0.0,
    }
}

/// A box from `lo` to `hi` in the frame `at` places, into `g` in the world's frame, its texture
/// laid in metres (`tile` metres to a repeat).
fn slab(g: &mut GeoBuilder, at: &Transform, lo: Vec3, hi: Vec3, tile: f32) {
    for axis in 0..3 {
        for s in [-1.0f32, 1.0] {
            // The face's two in-plane axes: across it (u) and up it (v; for a top, the other).
            let (u, v) = match axis {
                0 => (2, 1),
                1 => (0, 2),
                _ => (0, 1),
            };
            let d = if s > 0.0 { hi[axis] } else { lo[axis] };
            let corner = |a: f32, b: f32| {
                let mut p = Vec3::ZERO;
                p[axis] = d;
                p[u] = a;
                p[v] = b;
                p
            };
            let q = [corner(lo[u], lo[v]), corner(hi[u], lo[v]), corner(hi[u], hi[v]), corner(lo[u], hi[v])];
            let mut out = Vec3::ZERO;
            out[axis] = s;
            let ids: Vec<u32> = q
                .iter()
                .map(|p| g.vert(at.transform_point(*p), Vec2::new(p[u] + p[axis] * 0.37, -p[v]) / tile))
                .collect();
            g.quad(ids[0], ids[1], ids[2], ids[3], at.rotation * out);
        }
    }
}

/// An icicle: a five-sided cone, point down.
fn icicle(g: &mut GeoBuilder, ic: &Icicle) {
    let tip = g.vert(ic.top - Vec3::Y * ic.length, Vec2::new(0.5, 1.0));
    let ring: Vec<(u32, Vec3)> = (0..5)
        .map(|k| {
            let a = k as f32 * std::f32::consts::TAU / 5.0 + ic.top.x * 3.0;
            let d = Vec3::new(a.cos(), 0.0, a.sin());
            (g.vert(ic.top + d * ic.radius, Vec2::new(k as f32 / 5.0, 0.0)), d)
        })
        .collect();
    for k in 0..5 {
        let (a, da) = ring[k];
        let (b, db) = ring[(k + 1) % 5];
        g.tri(a, b, tip, da + db);
    }
}

/// The rooftop meshes of the whole town, each in the world's frame.
pub struct Rooftops {
    pub stone: Mesh,
    pub render: Mesh,
    /// The caps and the dark flue under them.
    pub caps: Mesh,
    pub soot: Mesh,
    pub snow: Option<Mesh>,
    pub ice: Option<Mesh>,
    /// Each smoking chimney's mouth and how much it smokes.
    pub smoke: Vec<(Vec3, f32)>,
}

/// The town's rooftops, from `buildings`.
pub fn rooftops(buildings: &[Building], winter: bool) -> Rooftops {
    let (mut stone, mut render, mut caps, mut soot, mut snow, mut ice) = Default::default();
    let mut smoke = vec![];
    let thick = if winter { 0.45 } else { 0.15 };
    let mut n = 0;
    for (i, b) in buildings.iter().enumerate() {
        for ch in chimneys(b, i) {
            let (lo, hi) = (ch.lo, ch.hi);
            slab(if ch.stone { &mut stone } else { &mut render }, &ch.at, lo, hi, STONE_TILE);
            // A dark flue in the gap, four little posts, and a slab of a cap over them.
            let m = (lo + hi) / 2.0;
            let half = (hi - lo) / 2.0;
            let inner = Vec3::new(half.x - 0.1, 0.0, half.z - 0.1);
            slab(
                &mut soot,
                &ch.at,
                Vec3::new(m.x - inner.x, hi.y - 0.05, m.z - inner.z),
                Vec3::new(m.x + inner.x, hi.y + 0.01, m.z + inner.z),
                1.0,
            );
            for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let p = Vec3::new(m.x + sx * (half.x - 0.05), hi.y, m.z + sz * (half.z - 0.05));
                slab(&mut caps, &ch.at, p - Vec3::new(0.05, 0.0, 0.05), p + Vec3::new(0.05, CAP_GAP, 0.05), 1.0);
            }
            let over = Vec3::new(half.x + 0.1, 0.0, half.z + 0.1);
            let cap_lo = Vec3::new(m.x - over.x, hi.y + CAP_GAP, m.z - over.z);
            let cap_hi = Vec3::new(m.x + over.x, hi.y + CAP_GAP + 0.09, m.z + over.z);
            slab(&mut caps, &ch.at, cap_lo, cap_hi, 1.0);
            if winter {
                let inset = Vec3::new(0.04, 0.0, 0.04);
                slab(
                    &mut snow,
                    &ch.at,
                    Vec3::new(cap_lo.x, cap_hi.y, cap_lo.z) + inset,
                    cap_hi + Vec3::Y * 0.14 - inset,
                    1.0,
                );
            }
            let s = smoke_strength(n, winter);
            if s > 0.0 {
                smoke.push((ch.mouth(), s));
            }
            n += 1;
        }
        if winter {
            for ic in icicles(b, i, thick) {
                icicle(&mut ice, &ic);
            }
        }
    }
    let some = |g: GeoBuilder| (!g.idx.is_empty()).then(|| g.build());
    let (snow, ice): (GeoBuilder, GeoBuilder) = (snow, ice);
    Rooftops {
        stone: stone.build(),
        render: render.build(),
        caps: caps.build(),
        soot: soot.build(),
        snow: some(snow),
        ice: some(ice),
        smoke,
    }
}

/// A puff of smoke from the chimney at `mouth`.
#[derive(Clone, Copy, Debug)]
pub struct Smoke {
    pub mouth: Vec3,
    pub strength: f32,
    pub phase: f32,
    pub speed: f32,
    pub seed: f32,
}

/// The town's smoke: every puff, and one mesh a step of alpha (with that step's material), which
/// the puffs are written into each frame. A thousand puffs are a dozen draws, not a thousand.
#[derive(Resource)]
pub struct SmokeBatch {
    pub puffs: Vec<Smoke>,
    /// The mesh of each step but the clearest, which is not drawn.
    pub meshes: Vec<Handle<Mesh>>,
}

/// The step of alpha a puff `f` of the way through its life is drawn with, 0 for clear.
pub fn smoke_level(f: f32, seed: f32, strength: f32) -> usize {
    let a = puff(f, seed, WIND).alpha * strength;
    ((a * (SMOKE_LEVELS - 1) as f32).round() as usize).min(SMOKE_LEVELS - 1)
}

/// Puffs as quads in a mesh: each `(centre, size, roll)` turned to face `eye` and by `roll` (rad)
/// about the line to it, with the normal it had as a quad of its own (towards the eye).
pub fn puff_quads(puffs: &[(Vec3, f32, f32)], eye: Vec3) -> Mesh {
    let n = puffs.len().max(1);
    let (mut pos, mut nrm, mut uv, mut idx) =
        (Vec::with_capacity(4 * n), Vec::with_capacity(4 * n), Vec::with_capacity(4 * n), Vec::with_capacity(6 * n));
    for &(c, size, roll) in puffs {
        let turn =
            Transform::from_translation(c).looking_at(2.0 * c - eye, Vec3::Y).rotation * Quat::from_rotation_z(roll);
        let (r, u, normal) = (turn * Vec3::X * size * 0.5, turn * Vec3::Y * size * 0.5, turn * Vec3::Z);
        let base = pos.len() as u32;
        for (p, t) in
            [(c - r - u, [0.0, 1.0]), (c + r - u, [1.0, 1.0]), (c + r + u, [1.0, 0.0]), (c - r + u, [0.0, 0.0])]
        {
            pos.push(p.to_array());
            nrm.push(normal.to_array());
            uv.push(t);
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    // An empty mesh is one degenerate triangle: GPU buffers are never empty.
    if idx.is_empty() {
        pos = vec![[0.0; 3]; 3];
        nrm = vec![[0.0, 1.0, 0.0]; 3];
        uv = vec![[0.0; 2]; 3];
        idx = vec![0, 1, 2];
    }
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(bevy::mesh::Indices::U32(idx))
}

/// A soft, lumpy round puff: white, its alpha falling off to nothing at the edge.
fn puff_texture() -> Image {
    let size = 64u32;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = ((x as f32 + 0.5) / size as f32 * 2.0 - 1.0, (y as f32 + 0.5) / size as f32 * 2.0 - 1.0);
            let r = (u * u + v * v).sqrt();
            let lumps = fbm(u * 2.5 + 4.0, v * 2.5 + 9.0, 3);
            let a = ((1.0 - r) * 2.2).clamp(0.0, 1.0).powf(1.3) * (0.6 + 0.7 * lumps).min(1.0);
            let shade = (215.0 + 40.0 * lumps) as u8;
            data.extend_from_slice(&[shade, shade, shade, (a * 255.0) as u8]);
        }
    }
    Image::new(
        Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// The chimneys, their smoke and the icicles of the town.
pub fn spawn_rooftops(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    if crate::terrain::real().is_some() {
        return;
    }
    let winter = crate::environment::winter();
    let r = rooftops(&crate::terrain::buildings(), winter);
    let stone_tex = images.add(crate::mesh_util::texture(256, |u, v| {
        crate::building::stone_albedo(u * STONE_TILE, (1.0 - v) * STONE_TILE)
    }));
    let stone =
        materials.add(StandardMaterial { base_color_texture: Some(stone_tex), perceptual_roughness: 0.9, ..default() });
    let render = materials.add(StandardMaterial {
        base_color: Color::srgb(0.78, 0.75, 0.69),
        perceptual_roughness: 0.9,
        ..default()
    });
    let caps = materials.add(StandardMaterial {
        base_color: Color::srgb(0.13, 0.13, 0.14),
        perceptual_roughness: 0.6,
        metallic: 0.3,
        ..default()
    });
    let soot = materials.add(StandardMaterial { base_color: Color::srgb(0.02, 0.02, 0.02), ..default() });
    use crate::model::spawn_tiled as tiled;
    tiled(commands, meshes, r.stone, &stone, Name::new("chimneys"));
    tiled(commands, meshes, r.render, &render, Name::new("chimneys"));
    tiled(commands, meshes, r.caps, &caps, Name::new("chimneys"));
    tiled(commands, meshes, r.soot, &soot, (Name::new("chimneys"), NotShadowCaster));
    if let Some(m) = r.snow {
        let snow = materials.add(StandardMaterial {
            base_color: Color::srgb(0.90, 0.92, 0.95),
            perceptual_roughness: 0.7,
            ..default()
        });
        tiled(commands, meshes, m, &snow, (Name::new("chimneys"), NotShadowCaster));
    }
    if let Some(m) = r.ice {
        let ice = materials.add(StandardMaterial {
            base_color: Color::srgb(0.80, 0.88, 0.97),
            perceptual_roughness: 0.12,
            reflectance: 0.6,
            emissive: LinearRgba::rgb(0.10, 0.13, 0.18),
            ..default()
        });
        tiled(commands, meshes, m, &ice, (Name::new("icicles"), NotShadowCaster));
    }

    // The smoke: soft camera-facing puffs, alpha blended, casting no shadow.
    let tex = images.add(puff_texture());
    let levels: Vec<Handle<StandardMaterial>> = (0..SMOKE_LEVELS)
        .map(|k| {
            let a = SMOKE_ALPHA * k as f32 / (SMOKE_LEVELS - 1) as f32;
            materials.add(StandardMaterial {
                base_color: Color::srgba(SMOKE[0], SMOKE[1], SMOKE[2], a),
                base_color_texture: Some(tex.clone()),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 1.0,
                reflectance: 0.0,
                emissive: LinearRgba::rgb(SMOKE_GLOW[0] * a, SMOKE_GLOW[1] * a, SMOKE_GLOW[2] * a),
                ..default()
            })
        })
        .collect();
    let mut puffs = Vec::new();
    for (k, (mouth, strength)) in r.smoke.iter().enumerate() {
        let speed = 0.85 + 0.3 * rnd(k, 41);
        for p in 0..PUFFS {
            let phase = (p as f32 + 0.6 * rnd(k * PUFFS + p, 42)) / PUFFS as f32;
            puffs.push(Smoke { mouth: *mouth, strength: *strength, phase, speed, seed: rnd(k * PUFFS + p, 43) });
        }
    }
    let mut batch = SmokeBatch { puffs, meshes: Vec::new() };
    for level in levels.into_iter().skip(1) {
        let mesh = meshes.add(puff_quads(&[], Vec3::ZERO));
        commands.spawn((
            Name::new("smoke"),
            rt(mesh.clone(), level, Transform::IDENTITY),
            // The puffs move every frame, and the mesh's bounds are not kept up with them.
            bevy::camera::visibility::NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
        ));
        batch.meshes.push(mesh);
    }
    commands.insert_resource(batch);
}

/// Each puff rises, grows, drifts and fades, and turns to face the camera: written, each frame,
/// into the mesh of its step of alpha. Blended puffs of one colour look the same in any order,
/// so the steps need no sorting.
pub fn drift_smoke(
    time: Res<Time>,
    camera: Query<&Transform, With<MainCamera>>,
    parked: Res<ParkedFrom>,
    batch: Option<Res<SmokeBatch>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Some(batch), Ok(cam)) = (batch, camera.single()) else { return };
    // Parked far above, the camera draws nothing worth facing.
    if parked.0.is_some() {
        return;
    }
    let t = time.elapsed_secs();
    let mut by_level: Vec<Vec<(Vec3, f32, f32)>> = vec![Vec::new(); batch.meshes.len()];
    for s in &batch.puffs {
        let f = (t / LIFE * s.speed + s.phase).fract();
        let k = smoke_level(f, s.seed, s.strength);
        if k == 0 {
            continue;
        }
        let p = puff(f, s.seed, WIND);
        by_level[k - 1].push((s.mouth + p.offset, p.size, s.seed * std::f32::consts::TAU + f * 0.8));
    }
    for (handle, level) in batch.meshes.iter().zip(&by_level) {
        if let Some(mut mesh) = meshes.get_mut(handle) {
            *mesh = puff_quads(level, cam.translation);
        }
    }
}

pub fn rooftops_plugin(app: &mut App) {
    app.add_systems(Update, drift_smoke.after(crate::EngineSet::Draw));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chalet(yaw: f32) -> Building {
        Building {
            center: Vec3::new(100.0, 24.0, 50.0),
            size: Vec3::new(11.0, 8.0, 8.5),
            yaw,
            roof: Roof::Gable(42.0),
            look: Look::Chalet,
        }
    }

    fn lodge() -> Building {
        Building {
            center: Vec3::new(-40.0, 30.0, 10.0),
            size: Vec3::new(13.0, 16.0, 26.0),
            yaw: 0.3,
            roof: Roof::Gable(34.0),
            look: Look::Lodge,
        }
    }

    fn corners(lo: Vec3, hi: Vec3, y: f32) -> [Vec3; 4] {
        [Vec3::new(lo.x, y, lo.z), Vec3::new(hi.x, y, lo.z), Vec3::new(hi.x, y, hi.z), Vec3::new(lo.x, y, hi.z)]
    }

    /// A chimney stands through the roof: its foot under the roof's surface all round, its top
    /// above the ridge, inside the walls.
    #[test]
    fn a_chimney_stands_through_the_roof() {
        let mut seen = 0;
        for (i, b) in [chalet(0.0), chalet(0.9), chalet(2.0), lodge()].iter().enumerate() {
            let roof = RoofShape::of(b.size, pitch_of(b).unwrap());
            for (k, ch) in chimneys(b, i * 7 + 3).iter().chain(&chimneys(b, i * 7 + 4)).enumerate() {
                seen += 1;
                for p in corners(ch.lo, ch.hi, ch.lo.y) {
                    let c = if roof.along_x { p.z } else { p.x };
                    let a = if roof.along_x { p.x } else { p.z };
                    assert!(
                        p.y < roof.surface(c) - 0.1,
                        "{i}/{k}: the foot {:.2} is under the roof {:.2}",
                        p.y,
                        roof.surface(c)
                    );
                    assert!(a.abs() < roof.la && c.abs() < roof.lc, "{i}/{k}: inside the walls");
                }
                assert!(ch.hi.y > roof.top + 0.4, "{i}/{k}: the top {:.2} clears the ridge {:.2}", ch.hi.y, roof.top);
                assert!(ch.hi.y < roof.top + 2.0, "{i}/{k}: not a factory stack");
                let m = ch.mouth();
                assert!(m.y > b.center.y + b.size.y / 2.0, "the smoke comes out above the roof");
                assert!(m.xz().distance(b.center.xz()) < b.size.length() / 2.0);
            }
        }
        assert!(seen >= 6);
    }

    #[test]
    fn a_lodge_has_two_chimneys_and_a_church_none() {
        assert_eq!(chimneys(&lodge(), 1).len(), 2);
        let church = Building { look: Look::Plain, ..chalet(0.0) };
        assert!(chimneys(&church, 1).is_empty());
        let tower = Building { roof: Roof::Other, ..chalet(0.0) };
        assert!(chimneys(&tower, 1).is_empty());
    }

    /// Most of the town's houses have a chimney.
    #[test]
    fn most_houses_have_a_chimney() {
        let houses: Vec<Building> =
            visualization_world::village::buildings().into_iter().filter(|b| b.look != Look::Plain).collect();
        if houses.is_empty() {
            return;
        }
        let with = houses.iter().enumerate().filter(|(i, b)| !chimneys(b, *i).is_empty()).count();
        assert!(with * 10 >= houses.len() * 7, "{with} of {} houses", houses.len());
        assert!(with * 10 < houses.len() * 10, "not quite every one");
    }

    #[test]
    fn the_eaves_are_the_roofs_level_edges() {
        let b = chalet(0.0);
        let h = crate::building::house_look(b.size, 42.0, Look::Chalet, true);
        let level: Vec<(Vec3, Vec3)> = h.edges.iter().copied().filter(|(a, b)| (a.y - b.y).abs() < 1e-4).collect();
        let eaves = RoofShape::of(b.size, 42.0).eaves(0.45);
        assert_eq!(eaves.len(), level.len());
        for (e, l) in eaves.iter().zip(&level) {
            assert!(e.0.distance(l.0) < 1e-3 && e.1.distance(l.1) < 1e-3, "{e:?} against {l:?}");
        }
    }

    /// Icicles hang along the eaves (not up the verges), some long and some short, under the
    /// fascia and well above the ground.
    #[test]
    fn icicles_hang_along_the_eaves() {
        let b = chalet(0.6);
        let roof = RoofShape::of(b.size, 42.0);
        let at = Transform::from_translation(b.center).with_rotation(Quat::from_rotation_y(b.yaw));
        let eave_y = b.center.y + roof.low - 0.45;
        let all: Vec<Icicle> = (0..6).flat_map(|i| icicles(&b, i, 0.45)).collect();
        assert!(all.len() > 150, "{} icicles on six houses", all.len());
        let foot = b.center.y - b.size.y / 2.0;
        for ic in &all {
            assert!((ic.top.y - eave_y).abs() < 0.02, "an icicle hangs from {:.2}, the eaves at {eave_y:.2}", ic.top.y);
            assert!(ic.top.y - ic.length > foot + 2.0, "it ends well above the ground");
            let local = at.compute_affine().inverse().transform_point3(ic.top);
            let c = if roof.along_x { local.z } else { local.x };
            assert!((c.abs() - roof.rc).abs() < 0.2, "on an eave ({:.2} across, eaves at {:.2})", c.abs(), roof.rc);
            assert!(ic.radius > 0.01 && ic.radius < 0.1);
        }
        let short = all.iter().filter(|i| i.length < 0.2).count();
        let long = all.iter().filter(|i| i.length > 0.4).count();
        assert!(short > all.len() / 5 && long > 5, "{short} short and {long} long of {}", all.len());
        let per_house: Vec<usize> = (0..12).map(|i| icicles(&b, i, 0.45).len()).collect();
        assert!(per_house.contains(&0) || per_house.iter().min() < per_house.iter().max(), "not all alike");
    }

    /// A puff rises from the chimney, grows, drifts downwind and fades away.
    #[test]
    fn a_puff_rises_grows_drifts_and_fades() {
        let wind = Vec3::new(0.6, 0.0, -0.2);
        for seed in [0.0, 0.37, 0.81] {
            let (a, b, c) = (puff(0.1, seed, wind), puff(0.5, seed, wind), puff(0.9, seed, wind));
            assert!(a.offset.y < b.offset.y && b.offset.y < c.offset.y, "it rises");
            assert!(a.size < b.size && b.size < c.size, "it grows");
            assert!(a.offset.dot(wind) < c.offset.dot(wind), "it drifts downwind");
            assert!(c.offset.y > 3.0, "it rises some metres");
            assert!(puff(0.0, seed, wind).alpha < 0.05, "it fades in");
            assert!(puff(0.999, seed, wind).alpha < 0.02, "and out");
            assert!(b.alpha > c.alpha && a.alpha > 0.1, "it thins as it goes");
        }
    }

    /// A plume reads from the air as soft wood smoke: thick at the chimney, it climbs well clear
    /// of the roof and spreads, still a soft plume halfway (seen from 120 m up), until it is
    /// nearly clear high up; about a quarter of the chimneys smoke clearly, the rest of the lit
    /// fires in faint wisps, so it never lies over the town as a fog. It is a light blue-grey,
    /// lighter than the roofs but greyer than the snow.
    #[test]
    fn a_plume_is_big_and_thick_enough_to_see_from_the_air() {
        for seed in [0.0, 0.5, 0.99] {
            let early = puff(0.15, seed, WIND);
            assert!(early.alpha > 0.55, "by the chimney, a puff is {:.2} opaque", early.alpha);
            let mid = puff(0.5, seed, WIND);
            assert!(mid.size > 4.5, "halfway, a puff is {:.1} m across", mid.size);
            assert!((0.5..0.8).contains(&mid.alpha), "halfway, a puff is {:.2} opaque", mid.alpha);
            let late = puff(0.85, seed, WIND);
            assert!(late.size > 6.5, "late on, a puff is {:.1} m across", late.size);
            assert!(late.alpha < 0.16, "high up, a puff is {:.2} opaque", late.alpha);
            assert!(late.offset.y > 9.0, "it climbs {:.1} m", late.offset.y);
            assert!(late.offset.xz().length() > 3.0, "and drifts {:.1} m downwind", late.offset.xz().length());
        }
        // About a quarter smoke clearly: a soft plume halfway up, as opaque as it is drawn.
        let seen = |i: usize| puff(0.5, 0.5, WIND).alpha * smoke_strength(i, true) * SMOKE_ALPHA;
        let clear = (0..400).filter(|&i| seen(i) > 0.4).count();
        assert!((80..=120).contains(&clear), "{clear} of 400 chimneys smoke clearly");
        assert!((0..400).all(|i| seen(i) < 0.75), "a plume as thick as fog");
        // The other lit fires: faint wisps, not a haze.
        let faint = (0..400).filter(|&i| (0.0..=0.4).contains(&seen(i)) && smoke_strength(i, true) > 0.0).count();
        assert!(faint <= 220, "{faint} faint wisps");
        assert!(
            (0..400).all(|i| {
                let s = smoke_strength(i, true);
                s == 0.0 || s >= 0.3
            }),
            "too faint to see"
        );
        let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!((0.62..0.74).contains(&lum(SMOKE)), "the smoke's lightness {:.2}", lum(SMOKE));
        const { assert!(SMOKE[2] > SMOKE[0] + 0.03, "the smoke is blue-grey") };
    }

    /// The town's smoke is a dozen meshes rewritten each frame: each puff a quad square to the
    /// camera, its size across, round its centre, lit from behind.
    #[test]
    fn the_puffs_are_quads_facing_the_camera_in_a_few_meshes() {
        let eye = Vec3::new(100.0, 50.0, -20.0);
        let puffs = [(Vec3::new(10.0, 20.0, 30.0), 2.0, 0.0), (Vec3::new(-5.0, 8.0, 1.0), 4.0, 1.1)];
        let m = puff_quads(&puffs, eye);
        let pos = m.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|a| a.as_float3()).unwrap();
        let nrm = m.attribute(Mesh::ATTRIBUTE_NORMAL).and_then(|a| a.as_float3()).unwrap();
        assert_eq!((pos.len(), m.indices().unwrap().len()), (8, 12));
        for (k, (c, size, _)) in puffs.iter().enumerate() {
            let quad: Vec<Vec3> = pos[4 * k..4 * k + 4].iter().map(|p| Vec3::from(*p)).collect();
            let centre = quad.iter().sum::<Vec3>() / 4.0;
            assert!(centre.abs_diff_eq(*c, 1e-4));
            assert!((quad[0].distance(quad[1]) - size).abs() < 1e-4, "its size across");
            let toward = (eye - *c).normalize();
            assert!(quad.iter().all(|p| (*p - centre).dot(toward).abs() < 1e-4), "square to the eye");
            assert!(nrm[4 * k..4 * k + 4].iter().all(|n| Vec3::from(*n).abs_diff_eq(toward, 1e-4)));
        }
        // No puffs is still a mesh the GPU takes.
        assert_eq!(puff_quads(&[], eye).indices().unwrap().len(), 3);
        // The clearest step is never drawn, and only it: every other step has a mesh.
        assert_eq!(smoke_level(0.0, 0.5, 1.0), 0);
        assert!((0..100).map(|k| smoke_level(k as f32 / 100.0, 0.3, 1.0)).max() == Some(SMOKE_LEVELS - 1));
    }

    #[test]
    fn most_chimneys_smoke_in_winter_and_few_in_summer() {
        let winter = (0..100).filter(|i| smoke_strength(*i, true) > 0.0).count();
        let summer = (0..100).filter(|i| smoke_strength(*i, false) > 0.0).count();
        assert!((60..=95).contains(&winter), "{winter} in winter");
        assert!((1..=20).contains(&summer), "{summer} in summer");
        assert!((0..100).all(|i| smoke_strength(i, true) >= smoke_strength(i, false)));
    }
}

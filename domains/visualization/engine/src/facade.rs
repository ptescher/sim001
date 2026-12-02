//! The houses' facades, a bay and a storey at a time: each wall is cut into cells one bay wide and
//! a storey high (`building`), and each cell is laid from one cell of an atlas, chosen per house
//! and per window. A window is painted as a joiner builds it: a casing in the house's frame
//! colour round two sashes with a cross mullion (or glazing bars, or a lodge's two glazed doors),
//! a sill under it and a head board over it, shutters beside it where the wall has room for them
//! (green, red, flamed or plain boards, per house), and behind the glass curtains half drawn now
//! and then. At dusk most rooms are lit, more or less brightly and more or less warm, a lamp's
//! silhouette in some, and some rooms are dark.
//!
//! The atlas has a column per palette (a house's timber or plaster, its frame and shutter colours
//! and the cut of its windows) and a row per kind of cell (a blank wall, a window with its room
//! dark or lit, shutters open or closed), each twice: for the ground floor and the floors above.
//! So every house of a look shares one material, and the town's houses are still a handful of
//! merged meshes.

use crate::building::{BAY, LODGE_WINDOW, PLASTER_WINDOW, STOREY, TIMBER_WINDOW, Window};
use crate::terrain::{Look, fbm};
use bevy::prelude::*;

/// How many palettes each look has: the atlas's columns.
pub const PALETTES: usize = 8;
/// A cell of the albedo atlas, in texels: a bay by a storey at about 1.6 cm a texel.
pub const CELL: (u32, u32) = (192, 180);
/// The light atlas is this much coarser than the albedo atlas.
const LIGHT_SCALE: u32 = 2;

/// What a room behind a window is like: lit or dark, the curtains open or half drawn, a lamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Room {
    Dark,
    /// Dark, the curtains half drawn.
    Drawn,
    Lit,
    /// Lit, the curtains half drawn (the light comes through them, dimmer and warmer).
    LitDrawn,
    /// Lit by a lamp on the sill: its shade in silhouette.
    Lamp,
}

/// What a cell of a wall shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Wall only: where no window fits.
    Blank,
    /// A window without shutters.
    Window(Room),
    /// A window between open shutters.
    Shuttered(Room),
    /// A window with its shutters closed over it.
    Closed,
}

impl Kind {
    /// Whether the room shows light at dusk.
    pub fn lit(self) -> bool {
        matches!(self, Kind::Window(r) | Kind::Shuttered(r) if matches!(r, Room::Lit | Room::LitDrawn | Room::Lamp))
    }

    pub fn window(self) -> bool {
        self != Kind::Blank
    }
}

/// What room a wall leaves for a window in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// No window: the wall ends, or the roof comes down, too close.
    None,
    /// A window, but no room beside it for its shutters.
    Window,
    /// A window and its shutters open beside it.
    Shutters,
}

/// How a window's glass is divided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Two sashes and a transom: four panes.
    Cross,
    /// Two sashes, each of three panes over one another.
    Sashes,
    /// A lodge's two glazed doors to the balcony, a fanlight over them.
    Doors,
}

/// A house's shutters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shutter {
    /// Louvred, painted.
    Painted([f32; 3]),
    /// Painted in flames: diagonal bands of the colour and white.
    Flamed([f32; 3]),
    /// Plain boards with a brace.
    Boards([f32; 3]),
}

impl Shutter {
    pub fn colour(self) -> [f32; 3] {
        match self {
            Shutter::Painted(c) | Shutter::Flamed(c) | Shutter::Boards(c) => c,
        }
    }
}

/// A house's colours and the cut of its windows (linear albedo).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The timber of the walls (or the plaster).
    pub wall: [f32; 3],
    /// The window casings, sashes and sills.
    pub frame: [f32; 3],
    pub shutter: Option<Shutter>,
    pub style: Style,
    pub curtain: [f32; 3],
    /// A ground floor plastered white over its stone (else bare stone).
    pub rendered: bool,
}

// Timber: honey-coloured new larch, mid brown, old dark larch and sun-burnt nearly black.
const HONEY: [f32; 3] = [0.34, 0.20, 0.095];
const MID: [f32; 3] = [0.26, 0.15, 0.072];
const DARK: [f32; 3] = [0.17, 0.095, 0.05];
const BURNT: [f32; 3] = [0.115, 0.068, 0.04];
// Frames.
const WHITE: [f32; 3] = [0.80, 0.79, 0.75];
const CREAM: [f32; 3] = [0.74, 0.69, 0.57];
const PINE: [f32; 3] = [0.42, 0.26, 0.13];
const BROWN: [f32; 3] = [0.16, 0.095, 0.05];
// Shutters.
const GREEN: [f32; 3] = [0.045, 0.16, 0.075];
const RED: [f32; 3] = [0.34, 0.045, 0.035];
const LARCH: [f32; 3] = [0.30, 0.175, 0.085];
const OLD: [f32; 3] = [0.20, 0.115, 0.055];
// Curtains: lace, and red and green check.
const LACE: [f32; 3] = [0.74, 0.71, 0.63];
const CHECK: [f32; 3] = [0.45, 0.10, 0.08];
const LODEN: [f32; 3] = [0.20, 0.28, 0.17];

/// Palette `i` (mod [`PALETTES`]) of `look`.
pub fn palette(look: Look, i: usize) -> Palette {
    use Shutter::*;
    use Style::*;
    let p = |wall, frame, shutter, style, curtain, rendered| Palette { wall, frame, shutter, style, curtain, rendered };
    match look {
        Look::Chalet => [
            p(HONEY, WHITE, Some(Painted(GREEN)), Cross, LACE, true),
            p(MID, WHITE, Some(Painted(RED)), Sashes, LACE, true),
            p(DARK, WHITE, Some(Flamed(GREEN)), Cross, CHECK, true),
            p(HONEY, PINE, Some(Boards(OLD)), Sashes, LACE, false),
            p(MID, CREAM, Some(Painted(GREEN)), Sashes, LODEN, true),
            p(DARK, WHITE, Some(Painted(RED)), Cross, LACE, false),
            p(BURNT, CREAM, Some(Boards(LARCH)), Cross, CHECK, true),
            p(MID, BROWN, Some(Painted(GREEN)), Cross, LACE, true),
        ][i % PALETTES],
        // Lodges: dark timber, frames dark or white, no shutters (they have balconies).
        Look::Lodge => {
            let t = |k: f32, warm: f32| [0.062 * k * warm, 0.042 * k, 0.03 * k / warm];
            [
                p(t(1.0, 1.0), BROWN, None, Doors, LACE, false),
                p(t(1.3, 1.1), WHITE, None, Doors, LACE, false),
                p(t(0.85, 1.0), PINE, None, Doors, CHECK, false),
                p(t(1.6, 1.15), BROWN, None, Doors, LACE, false),
                p(t(1.1, 0.95), CREAM, None, Doors, LODEN, false),
                p(t(0.9, 1.05), WHITE, None, Doors, LACE, false),
                p(t(1.4, 1.0), PINE, None, Doors, LACE, false),
                p(t(1.2, 1.1), BROWN, None, Doors, CHECK, false),
            ][i % PALETTES]
        }
        // Plaster: white, cream, ochre and a pale pink, shutters on most.
        Look::Plain => {
            let (w, c, o, r) = ([0.80, 0.79, 0.75], [0.79, 0.73, 0.60], [0.74, 0.60, 0.38], [0.78, 0.67, 0.61]);
            [
                p(w, WHITE, Some(Painted(GREEN)), Cross, LACE, false),
                p(c, WHITE, Some(Painted(RED)), Sashes, LACE, false),
                p(o, WHITE, Some(Painted(GREEN)), Cross, CHECK, false),
                p(w, PINE, Some(Boards(LARCH)), Sashes, LACE, false),
                p(r, WHITE, None, Cross, LACE, false),
                p(c, BROWN, Some(Flamed(GREEN)), Cross, LODEN, false),
                p(w, CREAM, Some(Flamed(RED)), Sashes, LACE, false),
                p(o, BROWN, None, Sashes, LACE, false),
            ][i % PALETTES]
        }
    }
}

/// A well-mixed hash of two numbers.
pub fn mix(a: u32, b: u32) -> u32 {
    let mut x = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_add(0x7F4A_7C15).rotate_left(13);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^ (x >> 16)
}

/// A hash as a number in [0, 1).
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// A house's seed, from where it stands: the same house gets the same facade every run.
pub fn house_seed(centre: Vec3) -> u32 {
    mix((centre.x * 10.0).round() as i32 as u32, (centre.z * 10.0).round() as i32 as u32)
}

/// The palette of the house with `seed`.
pub fn palette_of(seed: u32) -> usize {
    (mix(seed, 0x5EED) % PALETTES as u32) as usize
}

/// The window of `look`.
pub fn window(look: Look) -> Window {
    match look {
        Look::Chalet => TIMBER_WINDOW,
        Look::Lodge => LODGE_WINDOW,
        Look::Plain => PLASTER_WINDOW,
    }
}

/// How far an open shutter reaches from the window's middle (m): each leaf is half the window.
fn shutter_reach(w: Window) -> f32 {
    2.0 * w.half_w + 0.03
}

/// What room the wall leaves for a window in bay `k` of storey `j`, on a wall `len` long whose top
/// is `top(x)` metres above its foot at `x` along it: a window where it stands clear of the wall's
/// ends and under the roof, and shutters where they do too.
pub fn fit(look: Look, len: f32, top: &dyn Fn(f32) -> f32, k: usize, j: usize) -> Fit {
    let w = window(look);
    let x = BAY / 2.0 + BAY * k as f32;
    let head = j as f32 * STOREY + w.head + 0.05;
    let clear = |reach: f32| x - reach >= 0.0 && x + reach <= len && top(x - reach).min(top(x + reach)) >= head;
    if !clear(w.half_w + 0.05) {
        Fit::None
    } else if clear(shutter_reach(w) + 0.05) {
        Fit::Shutters
    } else {
        Fit::Window
    }
}

/// The kind of a cell that leaves `fit` for a window, on a house of palette `pal`, by hash `h`:
/// of the windows with shutters some are shut, and of the rest most rooms are lit at dusk.
pub fn choose(look: Look, pal: usize, fit: Fit, h: u32) -> Kind {
    if fit == Fit::None {
        return Kind::Blank;
    }
    let r = unit(mix(h, 1));
    let room = match r {
        r if r < 0.24 => Room::Dark,
        r if r < 0.38 => Room::Drawn,
        r if r < 0.66 => Room::Lit,
        r if r < 0.86 => Room::LitDrawn,
        _ => Room::Lamp,
    };
    let shutters = fit == Fit::Shutters && palette(look, pal).shutter.is_some();
    if !shutters {
        Kind::Window(room)
    } else if unit(mix(h, 2)) < 0.12 {
        Kind::Closed
    } else {
        Kind::Shuttered(room)
    }
}

const ROOMS: [Room; 5] = [Room::Dark, Room::Drawn, Room::Lit, Room::LitDrawn, Room::Lamp];

/// The kinds of cell `look` has, in the atlas's order.
pub fn kinds(look: Look) -> Vec<Kind> {
    let mut k = vec![Kind::Blank];
    k.extend(ROOMS.map(Kind::Window));
    if look != Look::Lodge {
        k.extend(ROOMS.map(Kind::Shuttered));
        k.push(Kind::Closed);
    }
    k
}

/// The atlas's row of `kind` on the ground floor or above.
fn row(look: Look, kind: Kind, ground: bool) -> u32 {
    let ks = kinds(look);
    let i = ks.iter().position(|k| *k == kind).unwrap_or(0);
    (if ground { 0 } else { ks.len() } + i) as u32
}

/// The albedo atlas's size in texels.
pub fn atlas_size(look: Look) -> (u32, u32) {
    (PALETTES as u32 * CELL.0, 2 * kinds(look).len() as u32 * CELL.1)
}

/// The atlas's texture coordinates of the point `x` metres along and `y` up cell (`pal`, `kind`,
/// `ground`). The cell's edge texels are sampled half a texel in, so a neighbour never bleeds in.
pub fn cell_uv(look: Look, pal: usize, kind: Kind, ground: bool, x: f32, y: f32) -> Vec2 {
    let (w, h) = atlas_size(look);
    let (cw, ch) = (CELL.0 as f32, CELL.1 as f32);
    let (col, r) = ((pal % PALETTES) as f32, row(look, kind, ground) as f32);
    let u = col * cw + 0.5 + (x / BAY).clamp(0.0, 1.0) * (cw - 1.0);
    let v = r * ch + 0.5 + (1.0 - y / STOREY).clamp(0.0, 1.0) * (ch - 1.0);
    Vec2::new(u / w as f32, v / h as f32)
}

/// An atlas of `look` at `scale` (1, or coarser), each texel `f(palette, kind, ground, x, y)`.
fn atlas(look: Look, scale: u32, f: impl Fn(usize, Kind, bool, f32, f32) -> [f32; 3] + Sync) -> Image {
    let (w, h) = atlas_size(look);
    let ks = kinds(look);
    let (cw, ch) = (CELL.0 / scale, CELL.1 / scale);
    let s = scale as f32;
    crate::mesh_util::texture_rgba(w / scale, h / scale, false, |px, py| {
        let (pal, r) = ((px / cw) as usize, (py / ch) as usize);
        let (ix, iy) = ((px % cw) as f32, (py % ch) as f32);
        // The point this texel's centre stands for, as `cell_uv` lays the cell.
        let x = (((ix + 0.5) * s - 0.5) / (CELL.0 as f32 - 1.0)).clamp(0.0, 1.0) * BAY;
        let y = (1.0 - ((iy + 0.5) * s - 0.5) / (CELL.1 as f32 - 1.0)).clamp(0.0, 1.0) * STOREY;
        let (ground, kind) = (r < ks.len(), ks[r % ks.len()]);
        let c = f(pal, kind, ground, x, y);
        [c[0], c[1], c[2], 1.0]
    })
}

/// The albedo atlas of `look`.
pub fn albedo_atlas(look: Look) -> Image {
    atlas(look, 1, |p, k, g, x, y| albedo(look, p, k, g, x, y))
}

/// The light atlas of `look`: what glows behind the glass at dusk (a material's emissive texture,
/// scaled by its emissive strength).
pub fn light_atlas(look: Look) -> Image {
    atlas(look, LIGHT_SCALE, |p, k, _, x, y| light(look, p, k, x, y))
}

/// Value noise that repeats every bay along the wall: cells laid side by side meet without a seam.
fn noise(x: f32, y: f32, scale: (f32, f32), octaves: u32) -> f32 {
    let t = x / BAY;
    let a = fbm(x * scale.0, y * scale.1, octaves);
    let b = fbm((x - BAY) * scale.0, y * scale.1, octaves);
    a + (b - a) * t
}

fn scale(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| v * k)
}

/// Rubble granite laid in rough courses, its joints repeating every bay: warm grey stones, each
/// its own shade and a little warmer or cooler, flecked, darker toward their edges, in pale lime
/// mortar a finger wide.
pub fn stone(x: f32, y: f32) -> [f32; 3] {
    let course = STOREY / 7.0;
    let row = (y / course).floor();
    let n = (BAY / (0.5 + 0.35 * fbm(row * 3.1, 0.0, 1))).round().max(2.0);
    let block = BAY / n;
    let shift = if row as i32 % 2 == 0 { 0.0 } else { block * 0.5 };
    let (u, v) = (((x + shift) / block).fract(), (y / course).fract());
    // The joints: about 1.5 cm of mortar, wavering a little, so the stones are not cut blocks.
    let waver = 0.012 * (noise(x, y, (3.0, 3.0), 2) - 0.5);
    let jx = u.min(1.0 - u) * block + waver;
    let jy = v.min(1.0 - v) * course - waver;
    if jx < 0.0075 || jy < 0.0095 {
        let m = 0.34 + 0.05 * noise(x, y, (9.0, 9.0), 2);
        return [m * 1.03, m, m * 0.94];
    }
    let id = ((x + shift) / block).floor().rem_euclid(n);
    let h = |k: f32| fbm(id * 1.7 + k * 5.3, row * 2.3 - k * 3.1, 1);
    // Each stone its own shade of granite, from dark grey to a warm mid grey.
    let tone = 0.11 + 0.13 * h(0.0);
    let warm = h(1.0) - 0.5;
    let fleck = 0.82 + 0.32 * noise(x, y, (45.0, 45.0), 2);
    // Rounded: darker toward its edges, and under the joint above it, in its shadow.
    let edge = (jx.min(jy) / 0.05).clamp(0.0, 1.0);
    let under = if v > 0.85 { 0.85 } else { 1.0 };
    let t = tone * fleck * (0.72 + 0.28 * edge) * under;
    [t * (1.04 + 0.12 * warm), t, t * (0.94 - 0.10 * warm)]
}

/// The wall of a cell (no window) at `x`, `y`.
fn wall(look: Look, p: &Palette, ground: bool, x: f32, y: f32) -> [f32; 3] {
    let base = ground && y < STOREY * 0.95;
    match look {
        Look::Chalet | Look::Lodge if base => {
            if p.rendered {
                // Whitewashed render over the stone, a little uneven.
                scale([0.80, 0.78, 0.72], 0.9 + 0.1 * noise(x, y, (2.3, 2.3), 3))
            } else {
                stone(x, y)
            }
        }
        Look::Chalet => {
            // Larch boards laid flat, twelve to a storey, a beam at each floor.
            let board = (y / (STOREY / 12.0)).fract();
            let seam = if board < 0.07 { 0.55 } else { 1.0 };
            let grain = 0.86 + 0.2 * noise(x, y, (0.9, 9.0), 3);
            let beam = if y > STOREY - 0.05 || y < 0.03 { 0.7 } else { 1.0 };
            scale(p.wall, seam * grain * beam)
        }
        Look::Lodge => {
            // Upright boards, fifteen to a bay.
            let board = (x / (BAY / 15.0)).fract();
            let seam = if board < 0.08 { 0.6 } else { 1.0 };
            let grain = 0.85 + 0.25 * noise(x, y, (9.0, 0.8), 3);
            scale(p.wall, seam * grain)
        }
        Look::Plain => {
            let v = 0.93 + 0.07 * noise(x, y, (1.7, 1.7), 3);
            scale(p.wall, if ground && y < 0.4 { 0.6 * v } else { v })
        }
    }
}

/// A shutter's leaf at `s` across it (0 at its hinge side, 1 at its free edge) and `t` up it.
fn shutter(sh: Shutter, s: f32, t: f32, width: f32, height: f32) -> [f32; 3] {
    let (sx, ty) = (s * width, t * height);
    let edge = sx < 0.035 || sx > width - 0.035 || ty < 0.035 || ty > height - 0.035;
    match sh {
        Shutter::Painted(c) => {
            if edge {
                return scale(c, 0.85);
            }
            // Louvres: a slat every 5.5 cm, its lower edge in shadow.
            let slat = (ty / 0.055).fract();
            scale(c, if slat < 0.3 { 0.5 } else { 1.0 + 0.15 * slat })
        }
        Shutter::Flamed(c) => {
            if edge {
                return scale(c, 0.8);
            }
            // Flames: pale tongues rising up the leaf, pointed at its middle, licking side to side.
            let d = (s - 0.5).abs() * width;
            let band = ((ty + 1.3 * d + 0.03 * (ty * 14.0).sin()) / 0.36).fract();
            if band < 0.72 { c } else { [0.70, 0.67, 0.58] }
        }
        Shutter::Boards(c) => {
            // Upright boards with a Z brace.
            let board = (sx / (width / 3.0)).fract();
            let seam = if board < 0.06 { 0.55 } else { 1.0 };
            let brace = (ty - 0.15).abs() < 0.04
                || (ty - (height - 0.15)).abs() < 0.04
                || (ty - (0.15 + (height - 0.3) * s)).abs() < 0.035;
            let grain = 0.9 + 0.15 * fbm(sx * 3.0, ty * 12.0, 2);
            scale(c, seam * grain * if brace { 0.75 } else { 1.0 })
        }
    }
}

/// Where the glass is divided, at `gx` from the window's middle and `gy` up the glass (of `gw`
/// half-width and `gh` height): a sash's stile or a glazing bar.
fn bar(style: Style, gx: f32, gy: f32, gw: f32, gh: f32) -> bool {
    let post = gx.abs() < 0.03;
    match style {
        Style::Cross => post || (gy - 0.62 * gh).abs() < 0.025,
        Style::Sashes => post || (gy - gh / 3.0).abs() < 0.013 || (gy - 2.0 * gh / 3.0).abs() < 0.013,
        // Two doors, a fanlight over them, and a bar across each door.
        Style::Doors => {
            post || (gy - (gh - 0.45)).abs() < 0.03 || ((gy - (gh - 0.45) * 0.5).abs() < 0.015 && gx.abs() < gw)
        }
    }
}

/// The parts of a window at `bx` from its middle and `sy` above the storey's floor.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Wall,
    Sill,
    SillShadow,
    Head,
    /// An open shutter: across it and up it, 0 to 1.
    Leaf(f32, f32),
    /// The closed shutters.
    Shut(f32, f32),
    Casing,
    Bar,
    /// The glass, at (x from the middle, y up) in metres, and whether a curtain hangs there.
    Glass(f32, f32, bool),
}

fn part(look: Look, kind: Kind, bx: f32, sy: f32) -> Part {
    let w = window(look);
    let (hw, f) = (w.half_w, w.frame);
    let ax = bx.abs();
    let open = matches!(kind, Kind::Shuttered(_));
    let leaf = shutter_reach(w) - hw - 0.03;
    if kind == Kind::Blank {
        return Part::Wall;
    }
    if ax < hw + 0.06 && (w.sill - 0.06..w.sill).contains(&sy) && w.sill > 0.5 {
        return Part::Sill;
    }
    if ax < hw + 0.04 && (w.sill - 0.13..w.sill - 0.06).contains(&sy) && w.sill > 0.5 {
        return Part::SillShadow;
    }
    if ax < hw + 0.05 && (w.head..w.head + 0.06).contains(&sy) {
        return Part::Head;
    }
    if open && (hw + 0.03..hw + 0.03 + leaf).contains(&ax) && (w.sill + 0.02..w.head - 0.02).contains(&sy) {
        return Part::Leaf((ax - hw - 0.03) / leaf, (sy - w.sill - 0.02) / (w.head - w.sill - 0.04));
    }
    if ax >= hw || !(w.sill..w.head).contains(&sy) {
        return Part::Wall;
    }
    if kind == Kind::Closed {
        return Part::Shut(1.0 - ax / hw, (sy - w.sill) / (w.head - w.sill));
    }
    if ax > hw - f || sy < w.sill + f || sy > w.head - f {
        return Part::Casing;
    }
    let (gw, gh, gy) = (hw - f, w.head - w.sill - 2.0 * f, sy - w.sill - f);
    // Curtains half drawn: from each side to near the middle, tied back a little at the foot.
    let drawn =
        matches!(kind, Kind::Window(Room::Drawn | Room::LitDrawn) | Kind::Shuttered(Room::Drawn | Room::LitDrawn));
    Part::Glass(bx, gy, drawn && ax > (0.42 + 0.18 * (1.0 - gy / gh).powi(2)) * gw)
}

/// The albedo of cell (`pal`, `kind`, `ground`) of `look` at `x` along it and `y` up it.
pub fn albedo(look: Look, pal: usize, kind: Kind, ground: bool, x: f32, y: f32) -> [f32; 3] {
    let p = palette(look, pal);
    let w = window(look);
    let bx = x - BAY / 2.0;
    let mut pt = part(look, kind, bx, y);
    if let Part::Glass(gx, gy, curtain) = pt {
        let (gw, gh) = (w.half_w - w.frame, w.head - w.sill - 2.0 * w.frame);
        if bar(p.style, gx, gy, gw, gh) {
            pt = Part::Bar;
        } else {
            pt = Part::Glass(gx, gy, curtain);
        }
    }
    match pt {
        Part::Wall => wall(look, &p, ground, x, y),
        Part::Sill => scale(p.frame, if y > w.sill - 0.02 { 1.05 } else { 0.8 }),
        Part::SillShadow => scale(wall(look, &p, ground, x, y), 0.45),
        Part::Head => scale(p.frame, 0.85),
        Part::Leaf(s, t) | Part::Shut(s, t) => {
            let sh = p.shutter.unwrap_or(Shutter::Painted(GREEN));
            let leaf = shutter_reach(w) - w.half_w - 0.03;
            let c = shutter(sh, s, t, leaf, w.head - w.sill);
            // The closed pair meets in the middle.
            if matches!(pt, Part::Shut(..)) && bx.abs() < 0.012 { scale(c, 0.4) } else { c }
        }
        Part::Casing => {
            // The casing's inner edge is in its own shadow at the top.
            let inner_top = y > w.head - w.frame && y < w.head - w.frame * 0.4;
            scale(p.frame, if inner_top { 0.8 } else { 1.0 })
        }
        Part::Bar => scale(p.frame, 0.95),
        Part::Glass(gx, gy, curtain) => {
            let gh = w.head - w.sill - 2.0 * w.frame;
            // Under the casing's head the glass is in shadow.
            let shade = if gy > gh - 0.05 { 0.6 } else { 1.0 };
            if curtain {
                // Behind the glass, in folds.
                let fold = 0.8 + 0.2 * (gx * 70.0).sin();
                return scale(p.curtain, 0.55 * fold * shade);
            }
            // Dark glass with the sky in it: lighter toward the top, a streak across.
            let sky = 0.045 + 0.05 * (gy / gh) + 0.03 * (((gx + gy) * 4.0).sin() * 0.5 + 0.5).powi(8);
            let v = sky * shade;
            [v * 0.85, v * 0.95, v * 1.2]
        }
    }
}

/// How bright a house's lit windows glow, of [`crate::festive::WINDOW_GLOW`], seen close (a lodge's
/// big glazed doors dimmer): so a room stays amber and does not wash to cream, and the rooms'
/// brightness shows from window to window. From the air they glow brighter (`farglow`).
pub const HOUSE_GLOW: f32 = 0.5;
pub const LODGE_GLOW: f32 = 0.17;

/// The lit rooms' colours: deep amber mostly, some redder, some more golden (none pale: the
/// picture's highlights roll off toward white, so a pale amber comes out cream).
pub const ROOM_TONES: [[f32; 3]; 5] =
    [[1.0, 0.30, 0.05], [1.0, 0.21, 0.025], [1.0, 0.36, 0.08], [1.0, 0.42, 0.12], [1.0, 0.26, 0.04]];

/// How the room of cell (`pal`, `kind`) is lit: its colour and brightness, by its palette and kind
/// (amber mostly, some deeper and some whiter, some dimmer).
pub fn room_light(look: Look, pal: usize, kind: Kind) -> [f32; 3] {
    let h = mix(mix(look as u32, pal as u32), row(look, kind, false));
    let tones = ROOM_TONES;
    let tone = tones[(h % tones.len() as u32) as usize];
    let bright = 0.3 + 0.7 * unit(mix(h, 7));
    scale(tone, bright)
}

/// What glows in cell (`pal`, `kind`) of `look` at `x`, `y` at dusk (linear, 0 to 1): the glass of
/// a lit room, brightest round its lamp, dimmer and warmer through curtains; nothing on the
/// casing, the bars or the wall.
pub fn light(look: Look, pal: usize, kind: Kind, x: f32, y: f32) -> [f32; 3] {
    if !kind.lit() {
        return [0.0; 3];
    }
    let p = palette(look, pal);
    let w = window(look);
    let bx = x - BAY / 2.0;
    let Part::Glass(gx, gy, curtain) = part(look, kind, bx, y) else { return [0.0; 3] };
    let (gw, gh) = (w.half_w - w.frame, w.head - w.sill - 2.0 * w.frame);
    if bar(p.style, gx, gy, gw, gh) {
        return [0.0; 3];
    }
    let room = room_light(look, pal, kind);
    // A lamp hangs in the middle of the room: the glass is brighter there.
    let falloff = 1.0 - 0.35 * (gx / gw).powi(2) - 0.25 * (gy / gh - 0.6).powi(2);
    if curtain {
        let fold = 0.8 + 0.2 * (gx * 70.0).sin();
        return [room[0] * 0.4 * fold, room[1] * 0.3 * fold, room[2] * 0.2 * fold];
    }
    if matches!(kind, Kind::Window(Room::Lamp) | Kind::Shuttered(Room::Lamp)) {
        // A lamp on the sill, to one side: its shade and stand dark against the room, the wall
        // above it bright.
        let (lx, ly) = (gx - 0.45 * gw, gy);
        let shade_h = 0.24;
        let base = 0.32f32.min(gh * 0.35);
        let in_shade = (base..base + shade_h).contains(&ly) && lx.abs() < 0.2 - 0.08 * (ly - base) / shade_h;
        let stand = ly < base && lx.abs() < 0.025;
        let foot = ly < 0.04 && lx.abs() < 0.09;
        if in_shade || stand || foot {
            return scale(room, 0.06);
        }
        let glow = 1.0 + 0.6 * (-((lx * lx + (ly - base - shade_h).powi(2)) / 0.05)).exp();
        return scale(room, (falloff * glow).min(1.0 / room[0].max(0.01)));
    }
    scale(room, falloff)
}

// ---- balconies ----

/// The balustrade's repeat along a balcony (m): two sawn boards.
pub const BALUSTER_REPEAT: f32 = 0.30;

/// The balustrade's boards at `x` along a repeat (m) and `y` up it (0 to 1 of its height): their
/// colour, and 0 alpha where the alpine cut-outs are sawn through them (a vase between each pair
/// of boards, a heart in each board).
pub fn balustrade(x: f32, y: f32, height: f32) -> [f32; 4] {
    let board = BALUSTER_REPEAT / 2.0;
    let yy = y * height;
    // From the nearest joint between boards, and from the board's middle.
    let joint = ((x / board).round() * board - x).abs();
    let mid = x - ((x / board).floor() + 0.5) * board;
    // The vase: a slit that swells and narrows up the board.
    let t = (yy - 0.12) / (height - 0.24);
    let vase = if (0.0..=1.0).contains(&t) {
        0.004 + 0.034 * (std::f32::consts::PI * t).sin().powf(0.7) * (1.0 - 0.55 * (-(t - 0.72).powi(2) / 0.01).exp())
    } else {
        0.0
    };
    // The heart, point down, in the middle of each board.
    let (hx, hy) = (mid / 0.03, (yy - height * 0.62) / 0.03);
    let heart = (hx * hx + hy * hy - 1.0).powi(3) - hx * hx * hy.powi(3) < 0.0;
    if joint < vase || heart {
        return [0.0; 4];
    }
    let grain = 0.85 + 0.2 * fbm(x * 30.0, yy * 3.0, 3);
    // The sawn edges and the board's own edges a little darker.
    let edge = if joint < vase + 0.006 || joint < 0.006 { 0.7 } else { 1.0 };
    let c = scale([0.21, 0.125, 0.06], grain * edge);
    [c[0], c[1], c[2], 1.0]
}

/// The balustrade's texture: [`BALUSTER_REPEAT`] across, `height` metres up, repeating along.
pub fn balustrade_texture(height: f32) -> Image {
    let (w, h) = (128u32, (128.0 * height / BALUSTER_REPEAT).round() as u32);
    crate::mesh_util::texture_rgba(w, h, true, |px, py| {
        balustrade((px as f32 + 0.5) / w as f32 * BALUSTER_REPEAT, 1.0 - (py as f32 + 0.5) / h as f32, height)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: [f32; 3]) -> f32 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// A lit window glows on its glass, brightly, and not on the casing round it nor its bars;
    /// by day the casing is lighter than the glass in it (a white frame) or darker (a dark one).
    #[test]
    fn a_lit_window_has_a_darker_frame_around_a_brighter_pane() {
        for look in [Look::Chalet, Look::Lodge, Look::Plain] {
            let w = window(look);
            let kind = Kind::Window(Room::Lit);
            let (cx, pane_y) = (BAY / 2.0, w.sill + w.frame + 0.3);
            let pane_x = cx + (w.half_w - w.frame) * 0.5;
            let casing_x = cx + w.half_w - w.frame / 2.0;
            for pal in 0..PALETTES {
                let pane = lum(light(look, pal, kind, pane_x, pane_y));
                let casing = lum(light(look, pal, kind, casing_x, pane_y));
                let post = lum(light(look, pal, kind, cx, pane_y));
                assert!(pane > 0.1, "{look:?} {pal}: the pane glows {pane:.3}");
                assert!(casing < 0.2 * pane && post < 0.2 * pane, "{look:?} {pal}: casing {casing:.3}, post {post:.3}");
                let frame = lum(albedo(look, pal, kind, false, casing_x, pane_y));
                let glass = lum(albedo(look, pal, kind, false, pane_x, pane_y));
                assert!(
                    (frame - glass).abs() > 0.02,
                    "{look:?} {pal}: the casing {frame:.3} shows on the glass {glass:.3}"
                );
                // A sill under the window, unlike the wall beside it.
                if w.sill > 0.5 {
                    let sill = lum(albedo(look, pal, kind, false, cx, w.sill - 0.01));
                    let beside = lum(albedo(look, pal, kind, false, 0.05, w.sill - 0.01));
                    assert!((sill - beside).abs() > 0.02, "{look:?} {pal}: a sill {sill:.3} on the wall {beside:.3}");
                }
            }
            // Dark rooms and blank walls do not glow.
            assert_eq!(light(look, 0, Kind::Window(Room::Dark), pane_x, pane_y), [0.0; 3]);
            assert_eq!(light(look, 0, Kind::Blank, pane_x, pane_y), [0.0; 3]);
        }
    }

    /// Shutters open beside a window only where the wall has room for them: not by the wall's end
    /// nor under the roof's slope; there the window has none, and where not even the window fits
    /// the cell is blank wall.
    #[test]
    fn shutters_only_on_windows_with_wall_room_beside_them() {
        let flat = |_: f32| 100.0;
        // A bay's window and shutters reach 1.13 m each way from its middle, 1.5 m from the corner.
        assert_eq!(fit(Look::Chalet, 6.0, &flat, 0, 1), Fit::Shutters);
        assert_eq!(fit(Look::Chalet, 6.0, &flat, 1, 1), Fit::Shutters);
        assert_eq!(fit(Look::Chalet, 2.3, &flat, 0, 1), Fit::Window, "the wall ends beside the window");
        assert_eq!(fit(Look::Chalet, 1.9, &flat, 0, 1), Fit::None, "the wall ends at the window");
        // Under a gable: the roof comes down to 4 m at the wall's ends, up to 9 m in its middle.
        let gable = |x: f32| 4.0 + 5.0 * (1.0 - (x - 4.5).abs() / 4.5);
        assert_eq!(fit(Look::Chalet, 9.0, &gable, 1, 1), Fit::Shutters, "the middle bay");
        assert_eq!(fit(Look::Chalet, 9.0, &gable, 1, 2), Fit::Window, "the middle bay, up in the gable");
        assert_eq!(fit(Look::Chalet, 9.0, &gable, 0, 1), Fit::Window, "the slope cuts off the shutters");
        assert_eq!(fit(Look::Chalet, 9.0, &gable, 0, 2), Fit::None, "under the slope");
        // A window chosen there has no shutters; one with room may.
        for h in 0..200 {
            assert!(matches!(choose(Look::Chalet, 0, Fit::Window, h), Kind::Window(_)));
            assert_eq!(choose(Look::Chalet, 0, Fit::None, h), Kind::Blank);
        }
        assert!((0..200).any(|h| matches!(choose(Look::Chalet, 0, Fit::Shutters, h), Kind::Shuttered(_))));
        assert!((0..200).any(|h| choose(Look::Chalet, 0, Fit::Shutters, h) == Kind::Closed));
        // In the texture: shutter colour beside a shuttered window, wall beside a bare one.
        let w = window(Look::Chalet);
        let (x, y) = (BAY / 2.0 + w.half_w + 0.3, STOREY * 0.0 + 1.5);
        for pal in 0..PALETTES {
            let p = palette(Look::Chalet, pal);
            let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.35 * b[i].max(0.03));
            let shuttered = albedo(Look::Chalet, pal, Kind::Shuttered(Room::Dark), false, x, y);
            let bare = albedo(Look::Chalet, pal, Kind::Window(Room::Dark), false, x, y);
            assert!(!near(shuttered, bare), "{pal}: {shuttered:?} against the wall {bare:?}");
            assert!(near(bare, wall(Look::Chalet, &p, false, x, y)), "{pal}: bare {bare:?}");
        }
    }

    /// Each house has its palette, the same every time; across the town's houses every palette is
    /// used and none too much, and they differ in frame, shutter and timber.
    #[test]
    fn the_per_house_palette_is_deterministic_and_varied() {
        let houses: Vec<Vec3> =
            crate::terrain::buildings().iter().filter(|b| b.look == Look::Chalet).map(|b| b.center).collect();
        assert!(houses.len() > 50, "{} chalets", houses.len());
        let mut count = [0usize; PALETTES];
        for c in &houses {
            let p = palette_of(house_seed(*c));
            assert_eq!(p, palette_of(house_seed(*c)));
            count[p] += 1;
        }
        let n = houses.len() as f32;
        assert!(count.iter().all(|&k| k > 0), "every palette is used: {count:?}");
        assert!(count.iter().all(|&k| (k as f32) < 0.25 * n), "none is a quarter of the town: {count:?}");
        // Neighbours mostly differ.
        let mut same = 0;
        for (i, a) in houses.iter().enumerate() {
            let b = houses
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .min_by(|x, y| x.1.distance(*a).total_cmp(&y.1.distance(*a)))
                .unwrap()
                .1;
            same += (palette_of(house_seed(*a)) == palette_of(house_seed(*b))) as usize;
        }
        assert!((same as f32) < 0.3 * n, "{same} of {n} chalets look like their nearest neighbour");
        let distinct = |f: &dyn Fn(&Palette) -> String| {
            (0..PALETTES).map(|i| f(&palette(Look::Chalet, i))).collect::<std::collections::BTreeSet<_>>().len()
        };
        assert!(distinct(&|p| format!("{:?}", p.frame)) >= 3, "frame colours");
        assert!(distinct(&|p| format!("{:?}", p.shutter.map(Shutter::colour))) >= 3, "shutter colours");
        assert!(distinct(&|p| format!("{:?}", p.wall)) >= 3, "timber tones");
        assert!(distinct(&|p| format!("{:?}", p.style)) >= 2, "window cuts");
    }

    /// At dusk about half to three quarters of the windows are lit, in more than one warmth and
    /// brightness, some with the curtains drawn or a lamp in silhouette.
    #[test]
    fn the_lit_share_of_windows_at_dusk_is_plausible() {
        let mut kinds = vec![];
        for b in crate::terrain::buildings().iter().filter(|b| b.look != Look::Plain) {
            let h = crate::building::house_dressed(b.size, 40.0, b.look, false, house_seed(b.center));
            kinds.extend(h.cells.iter().map(|c| (b.look, c.palette, c.kind)));
        }
        let windows: Vec<_> = kinds.iter().filter(|k| k.2.window()).collect();
        assert!(windows.len() > 1000, "{} windows", windows.len());
        let lit = windows.iter().filter(|k| k.2.lit()).count() as f32 / windows.len() as f32;
        assert!((0.45..=0.75).contains(&lit), "{:.0} % of the windows are lit", lit * 100.0);
        let tones: std::collections::BTreeSet<String> =
            windows.iter().filter(|k| k.2.lit()).map(|k| format!("{:.2?}", room_light(k.0, k.1, k.2))).collect();
        assert!(tones.len() >= 8, "{} shades of light", tones.len());
        for room in [Room::LitDrawn, Room::Lamp, Room::Dark] {
            let n = windows.iter().filter(|k| matches!(k.2, Kind::Window(r) | Kind::Shuttered(r) if r == room)).count();
            assert!(n as f32 > 0.05 * windows.len() as f32, "{room:?}: {n}");
        }
        // A lamp's silhouette: dark on the lit glass.
        let w = window(Look::Chalet);
        let lamp = Kind::Window(Room::Lamp);
        let (gw, f) = (w.half_w - w.frame, w.frame);
        let shade = lum(light(Look::Chalet, 0, lamp, BAY / 2.0 + 0.45 * gw, w.sill + f + 0.42));
        let beside = lum(light(Look::Chalet, 0, lamp, BAY / 2.0 - 0.45 * gw, w.sill + f + 0.42));
        assert!(shade < 0.2 * beside, "the lamp's shade {shade:.3} against the room {beside:.3}");
    }

    /// A lit room is deep amber, red over green over blue by a margin, and stays so in the blue
    /// hour's picture: the brightest window seen close keeps its green and blue under the point
    /// where the picture rolls off toward white (emissive comes out in the picture as it is, but
    /// for the blue hour's exposure), so it reads amber, not cream.
    #[test]
    fn a_lit_room_stays_amber_in_the_blue_hours_picture() {
        let picture = crate::festive::WINDOW_GLOW * 2f32.powf(crate::camera::BLUE_HOUR_EXPOSURE);
        for tone in ROOM_TONES {
            assert!(tone[0] > 2.2 * tone[1] && tone[1] > 2.5 * tone[2], "{tone:?} is not amber");
            for glow in [HOUSE_GLOW, LODGE_GLOW] {
                let c = tone.map(|v| v * glow * picture);
                assert!(c[1] < 0.9 && c[2] < 0.3, "{tone:?} at {glow}: {c:.2?} washes toward cream");
                assert!(c[0] > 0.6 || glow == LODGE_GLOW, "{tone:?}: {c:.2?} too dim to read as lit");
            }
        }
        // From the air, boosted, the windows are bright enough to bloom.
        let far = ROOM_TONES[0][0] * HOUSE_GLOW * picture * crate::farglow::BOOST;
        assert!(far > 3.0, "far windows at {far:.2}");
    }

    /// A chalet's bare ground floor is granite, not light grey blocks: warm grey stones, each its
    /// own shade, darker than the snow's shadow, in paler mortar.
    #[test]
    fn the_ground_floors_stone_is_dark_varied_granite_in_mortar() {
        let (mut stones, mut mortar) = (vec![], vec![]);
        for i in 0..240 {
            for j in 0..240 {
                let (x, y) = (i as f32 / 240.0 * BAY, j as f32 / 240.0 * STOREY);
                let c = stone(x, y);
                // Mortar is near neutral and paler; a stone is anything darker.
                if lum(c) > 0.3 { mortar.push(c) } else { stones.push(c) }
            }
        }
        let n = (stones.len() + mortar.len()) as f32;
        let share = mortar.len() as f32 / n;
        assert!((0.04..0.25).contains(&share), "{:.0} % mortar", share * 100.0);
        let ls: Vec<f32> = stones.iter().map(|c| lum(*c)).collect();
        let mean = ls.iter().sum::<f32>() / ls.len() as f32;
        let sd = (ls.iter().map(|l| (l - mean).powi(2)).sum::<f32>() / ls.len() as f32).sqrt();
        assert!((0.08..0.22).contains(&mean), "the stones' mean {mean:.3}: not dark granite");
        assert!(sd > 0.15 * mean, "the stones vary by {sd:.3} round {mean:.3}: too even");
        let warm = stones.iter().filter(|c| c[0] > c[2] * 1.05).count() as f32 / stones.len() as f32;
        assert!(warm > 0.6, "{:.0} % of the stone is warm grey", warm * 100.0);
        // The chalets that show it: some palettes bare, the rest whitewashed.
        let bare = (0..PALETTES).filter(|&p| !palette(Look::Chalet, p).rendered).count();
        assert!((1..PALETTES).contains(&bare), "{bare} bare chalet palettes");
    }

    /// The balustrade is sawn boards with cut-outs through them: some light through, mostly wood.
    #[test]
    fn a_balustrade_has_cut_outs() {
        let h = 0.9;
        let (mut open, mut n) = (0, 0);
        for i in 0..120 {
            for j in 0..120 {
                let a = balustrade(i as f32 / 120.0 * BALUSTER_REPEAT, j as f32 / 120.0, h)[3];
                open += (a < 0.5) as usize;
                n += 1;
            }
        }
        let share = open as f32 / n as f32;
        assert!((0.08..0.35).contains(&share), "{:.0} % open", share * 100.0);
        // Solid at the top and bottom, where it meets the rails.
        assert!((0..30).all(|i| balustrade(i as f32 / 30.0 * BALUSTER_REPEAT, 0.02, h)[3] > 0.5));
        assert!((0..30).all(|i| balustrade(i as f32 / 30.0 * BALUSTER_REPEAT, 0.98, h)[3] > 0.5));
    }

    /// The atlas's cells: a point of a cell maps inside that cell, and the generator lays the cell
    /// where `cell_uv` looks for it.
    #[test]
    fn cells_map_into_their_own_place_in_the_atlas() {
        let look = Look::Chalet;
        let (w, h) = atlas_size(look);
        for kind in kinds(look) {
            for pal in [0, 5] {
                let r = row(look, kind, false);
                let lo = cell_uv(look, pal, kind, false, 0.0, STOREY);
                let hi = cell_uv(look, pal, kind, false, BAY, 0.0);
                assert!(
                    lo.x * w as f32 >= (pal as u32 * CELL.0) as f32
                        && hi.x * w as f32 <= ((pal as u32 + 1) * CELL.0) as f32
                );
                assert!(lo.y * h as f32 >= (r * CELL.1) as f32 && hi.y * h as f32 <= ((r + 1) * CELL.1) as f32);
            }
        }
    }
}

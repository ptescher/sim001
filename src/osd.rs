//! The OSD of the goggles: what a quadcopter's Betaflight draws over the picture of its camera.
//! Betaflight decides what is on it, and where. It sends the characters over MSP DisplayPort, as it
//! does to digital goggles, and this draws them as the OSD chip of an analog quadcopter does: 12 by
//! 18 pixels each, white with a black edge.
//!
//! The letters are the sim's own. A font file of Betaflight Configurator (`betaflight.mcm`) in the
//! data folder takes their place.

use crate::SharedSim;
use crate::camera::{CamMode, CamState};
use crate::hud::HudState;
use crate::sim::SimCore;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::time::{Duration, Instant};

/// A character (px).
const W: usize = 12;
const H: usize = 18;
/// The screen of an analog quadcopter (PAL), and of digital goggles.
const ANALOG: (usize, usize) = (30, 16);
const DIGITAL: (usize, usize) = (53, 20);
/// Betaflight sends it many times a second: after this long without, it is gone.
const SILENT: Duration = Duration::from_secs(1);

/// The characters on the goggles.
#[derive(Clone, Debug, PartialEq)]
pub struct Osd {
    pub cols: usize,
    pub rows: usize,
    /// Row by row. A space is nothing.
    pub cells: Vec<u8>,
    /// What Betaflight is drawing now, until it says that it is done.
    next: Vec<u8>,
    heard: Option<Instant>,
}

impl Osd {
    /// Blank, for a quadcopter with these settings.
    pub fn new(settings: &str) -> Osd {
        let digital = settings.lines().rev().find_map(|l| l.trim().strip_prefix("set vcd_video_system"));
        let hd = digital.is_some_and(|v| v.trim_start_matches([' ', '=']).trim() == "HD");
        let (cols, rows) = if hd { DIGITAL } else { ANALOG };
        let blank = vec![b' '; cols * rows];
        Osd { cols, rows, cells: blank.clone(), next: blank, heard: None }
    }

    /// The payload of one `MSP_DISPLAYPORT`.
    pub fn take(&mut self, payload: &[u8]) {
        self.heard = Some(Instant::now());
        match payload {
            // Clear.
            [2, ..] => self.next.fill(b' '),
            // A string: its row and column, and how it looks.
            [3, row, col, _, text @ ..] => {
                let (row, col) = (*row as usize, *col as usize);
                if row < self.rows {
                    for (x, c) in (col..self.cols).zip(text) {
                        self.next[row * self.cols + x] = *c;
                    }
                }
            }
            // Draw.
            [4, ..] => self.cells.clone_from(&self.next),
            _ => {}
        }
    }

    /// Betaflight is there and draws.
    pub fn live(&self) -> bool {
        self.heard.is_some_and(|at| at.elapsed() < SILENT)
    }

    #[cfg(test)]
    pub fn row(&self, row: usize) -> String {
        self.cells[row * self.cols..][..self.cols]
            .iter()
            .map(|&c| if c.is_ascii_graphic() { c as char } else { ' ' })
            .collect()
    }
}

/// The view is the picture in the goggles: from the camera, with Betaflight's OSD on it. The sim's
/// own readings are away, unless the pilot wants them (F8).
pub fn in_goggles(view: CamMode, c: &SimCore, readings: bool) -> bool {
    !readings && view == CamMode::Fpv && c.whoop_link.as_ref().is_some_and(|l| l.osd.as_ref().is_some_and(Osd::live))
}

/// One character: 0 is clear, 1 black, 2 white.
type Glyph = [[u8; W]; H];

#[derive(Resource)]
pub struct Font(Vec<Glyph>);

impl Font {
    /// The font in the data folder, or the sim's own.
    pub fn load(data: &std::path::Path) -> Font {
        let file = std::fs::read_to_string(data.join("betaflight.mcm")).ok();
        Font(file.and_then(|f| mcm(&f)).unwrap_or_else(own))
    }
}

/// A font file of the OSD chip: a heading, then 64 bytes of each character, in ones and zeros, two
/// for each pixel.
fn mcm(file: &str) -> Option<Vec<Glyph>> {
    let mut lines = file.lines().map(str::trim);
    if lines.next()? != "MAX7456" {
        return None;
    }
    let bytes: Vec<u8> =
        lines.filter(|l| !l.is_empty()).map(|l| u8::from_str_radix(l, 2).ok()).collect::<Option<_>>()?;
    let glyphs: Vec<Glyph> = bytes
        .as_chunks::<64>()
        .0
        .iter()
        .take(256)
        .map(|c| {
            std::array::from_fn(|y| {
                std::array::from_fn(|x| match c[(y * W + x) / 4] >> (6 - 2 * (x % 4)) & 3 {
                    0 => 1,
                    2 => 2,
                    _ => 0,
                })
            })
        })
        .collect();
    (glyphs.len() == 256).then_some(glyphs)
}

/// Space to underscore, five columns each, the lowest bit on top.
const LETTERS: [[u8; 5]; 64] = [
    [0, 0, 0, 0, 0],
    [0, 0, 0x5F, 0, 0],
    [0, 7, 0, 7, 0],
    [0x14, 0x7F, 0x14, 0x7F, 0x14],
    [0x24, 0x2A, 0x7F, 0x2A, 0x12],
    [0x23, 0x13, 0x08, 0x64, 0x62],
    [0x36, 0x49, 0x56, 0x20, 0x50],
    [0, 8, 7, 3, 0],
    [0, 0x1C, 0x22, 0x41, 0],
    [0, 0x41, 0x22, 0x1C, 0],
    [0x2A, 0x1C, 0x7F, 0x1C, 0x2A],
    [8, 8, 0x3E, 8, 8],
    [0, 0x50, 0x30, 0, 0],
    [8, 8, 8, 8, 8],
    [0, 0x60, 0x60, 0, 0],
    [0x20, 0x10, 8, 4, 2],
    [0x3E, 0x51, 0x49, 0x45, 0x3E],
    [0, 0x42, 0x7F, 0x40, 0],
    [0x72, 0x49, 0x49, 0x49, 0x46],
    [0x21, 0x41, 0x49, 0x4D, 0x33],
    [0x18, 0x14, 0x12, 0x7F, 0x10],
    [0x27, 0x45, 0x45, 0x45, 0x39],
    [0x3C, 0x4A, 0x49, 0x49, 0x31],
    [0x41, 0x21, 0x11, 9, 7],
    [0x36, 0x49, 0x49, 0x49, 0x36],
    [0x46, 0x49, 0x49, 0x29, 0x1E],
    [0, 0, 0x14, 0, 0],
    [0, 0x40, 0x34, 0, 0],
    [0, 8, 0x14, 0x22, 0x41],
    [0x14, 0x14, 0x14, 0x14, 0x14],
    [0, 0x41, 0x22, 0x14, 8],
    [2, 1, 0x59, 9, 6],
    [0x3E, 0x41, 0x5D, 0x59, 0x4E],
    [0x7C, 0x12, 0x11, 0x12, 0x7C],
    [0x7F, 0x49, 0x49, 0x49, 0x36],
    [0x3E, 0x41, 0x41, 0x41, 0x22],
    [0x7F, 0x41, 0x41, 0x41, 0x3E],
    [0x7F, 0x49, 0x49, 0x49, 0x41],
    [0x7F, 9, 9, 9, 1],
    [0x3E, 0x41, 0x41, 0x51, 0x73],
    [0x7F, 8, 8, 8, 0x7F],
    [0, 0x41, 0x7F, 0x41, 0],
    [0x20, 0x40, 0x41, 0x3F, 1],
    [0x7F, 8, 0x14, 0x22, 0x41],
    [0x7F, 0x40, 0x40, 0x40, 0x40],
    [0x7F, 2, 0x1C, 2, 0x7F],
    [0x7F, 4, 8, 0x10, 0x7F],
    [0x3E, 0x41, 0x41, 0x41, 0x3E],
    [0x7F, 9, 9, 9, 6],
    [0x3E, 0x41, 0x51, 0x21, 0x5E],
    [0x7F, 9, 0x19, 0x29, 0x46],
    [0x26, 0x49, 0x49, 0x49, 0x32],
    [3, 1, 0x7F, 1, 3],
    [0x3F, 0x40, 0x40, 0x40, 0x3F],
    [0x1F, 0x20, 0x40, 0x20, 0x1F],
    [0x3F, 0x40, 0x38, 0x40, 0x3F],
    [0x63, 0x14, 8, 0x14, 0x63],
    [3, 4, 0x78, 4, 3],
    [0x61, 0x59, 0x49, 0x4D, 0x43],
    [0, 0x7F, 0x41, 0x41, 0x41],
    [2, 4, 8, 0x10, 0x20],
    [0, 0x41, 0x41, 0x41, 0x7F],
    [4, 2, 1, 2, 4],
    [0x40, 0x40, 0x40, 0x40, 0x40],
];

/// The signs with a picture, each with its number in Betaflight (`drivers/osd_symbols.h`). Ten
/// pixels wide.
const SIGNS: &[(u8, &[&str])] = &[
    (
        0x01,
        &[
            "#########.",
            ".#..#..#..",
            "..#.#.#...",
            "...###....",
            "....#.....",
            "....#.....",
            "....#.....",
            "....#.....",
        ],
    ),
    (
        0x04,
        &[
            "##########",
            "##########",
            "....##....",
            "....##....",
            "....##....",
            "....##....",
            "....##....",
            "..........",
            ".##...##..",
            ".##...##..",
            ".#######..",
            ".##...##..",
            ".##...##..",
        ],
    ),
    (
        0x07,
        &[
            "....#.....",
            "#.#.#.....",
            "#######...",
            "#.#.#.#...",
            "#.#.#.#...",
            "..........",
            "..#....#..",
            ".#.#...#..",
            "#...#..##.",
            "#####..#.#",
            "#...#..#.#",
            "#...#..#.#",
        ],
    ),
    (
        0x0C,
        &[
            "..........",
            "..........",
            "..........",
            "########..",
            "##.##.##..",
            "##.##.##..",
            "##.##.##..",
            "##.##.##..",
        ],
    ),
    (0x0E, &["##.....##.", "##....#..#", ".....#....", ".....#....", ".....#....", "......#..#", ".......##."]),
    (
        0x13,
        &[
            "....##....",
            "....##....",
            "....##....",
            "....##....",
            "....##....",
            "....##....",
            "....##....",
            "....##....",
        ],
    ),
    (
        0x7B,
        &[
            "........##",
            "........##",
            "........##",
            ".....##.##",
            ".....##.##",
            ".....##.##",
            "..##.##.##",
            "..##.##.##",
            "..##.##.##",
            "##.##.##.#",
        ],
    ),
    (
        0x7F,
        &[
            "....##....",
            "...####...",
            "..######..",
            ".########.",
            "....##....",
            "....##....",
            "....##....",
            "....##....",
            "##########",
        ],
    ),
    (
        0x9B,
        &[
            "..######..",
            ".##.##.##.",
            "##..##..##",
            "##..##..##",
            "##..######",
            "##......##",
            "##......##",
            ".##....##.",
            "..######..",
        ],
    ),
    (
        0x9C,
        &[
            "..######..",
            ".##.##.##.",
            "##..##..##",
            "##..##..##",
            "##..######",
            "##......##",
            "##......##",
            ".##....##.",
            "..######..",
        ],
    ),
];

/// The sim's own letters and signs.
fn own() -> Vec<Glyph> {
    (0..=255u8).map(own_glyph).collect()
}

fn own_glyph(c: u8) -> Glyph {
    let mut white = [[false; W]; H];
    let letter = |c: u8, white: &mut [[bool; W]; H]| {
        for (x, column) in LETTERS[(c - b' ') as usize].iter().enumerate() {
            for y in 0..7 {
                if column >> y & 1 == 1 {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        white[2 + 2 * y + dy][1 + 2 * x + dx] = true;
                    }
                }
            }
        }
    };
    let mut fill = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| {
        ys.for_each(|y| xs.clone().for_each(|x| white[y][x] = true));
    };
    match c {
        // A battery: full to empty, and the one of the whole pack.
        0x90..=0x97 => {
            let full = if c == 0x97 { 6 } else { 0x96 - c as usize };
            fill(4..8, 1..3);
            fill(2..10, 3..4);
            fill(2..10, 16..17);
            fill(2..3, 3..17);
            fill(9..10, 3..17);
            fill(4..8, 15 - (full * 11).div_ceil(6)..15);
        }
        // The horizon: a bar at one of nine heights.
        0x80..=0x88 => {
            let y = (2 * (c as usize - 0x80)).clamp(1, H - 3);
            fill(0..W, y..y + 2);
        }
        0x72 | 0x74 => fill(1..11, 8..10),
        0x73 => {
            fill(1..11, 8..10);
            fill(5..7, 4..14);
        }
        // How much of the battery is used: a row of blocks.
        0x8A => fill(9..11, 4..14),
        0x8B => fill(1..11, 5..13),
        0x8C | 0x8F => fill(1..6, 5..13),
        0x8D => fill(1..11, 8..10),
        0x8E => fill(1..3, 4..14),
        0x06 => letter(b'V', &mut white),
        0x9A => letter(b'A', &mut white),
        b' '..=b'_' => letter(c, &mut white),
        _ => {
            if let Some((_, rows)) = SIGNS.iter().find(|(sign, _)| *sign == c) {
                let top = (H - rows.len()) / 2;
                for (y, row) in rows.iter().enumerate() {
                    row.bytes().enumerate().for_each(|(x, b)| white[top + y][1 + x] = b == b'#');
                }
            }
        }
    }
    // The black edge.
    std::array::from_fn(|y| {
        std::array::from_fn(|x| {
            let near = || {
                (y.max(1) - 1..=(y + 1).min(H - 1)).any(|j| (x.max(1) - 1..=(x + 1).min(W - 1)).any(|i| white[j][i]))
            };
            if white[y][x] { 2 } else { near() as u8 }
        })
    })
}

/// The picture of the whole screen, four bytes for each pixel.
fn paint(osd: &Osd, font: &Font) -> Vec<u8> {
    let wide = osd.cols * W;
    let mut out = vec![0; wide * osd.rows * H * 4];
    for (i, &c) in osd.cells.iter().enumerate().filter(|(_, c)| **c != b' ') {
        let (left, top) = (i % osd.cols * W, i / osd.cols * H);
        for (y, row) in font.0[c as usize].iter().enumerate() {
            for (x, &p) in row.iter().enumerate().filter(|(_, p)| **p != 0) {
                let at = 4 * ((top + y) * wide + left + x);
                out[at..at + 4].copy_from_slice(if p == 2 { &[245, 245, 245, 255] } else { &[0, 0, 0, 230] });
            }
        }
    }
    out
}

fn image(osd: &Osd, font: &Font) -> Image {
    let size = Extent3d { width: (osd.cols * W) as u32, height: (osd.rows * H) as u32, depth_or_array_layers: 1 };
    let mut image = Image::new(
        size,
        TextureDimension::D2,
        paint(osd, font),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image
}

#[derive(Component)]
struct Screen;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn).add_systems(Update, update.in_set(crate::SimSet::Visual));
}

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            // Over the scene, and under what the games draw.
            GlobalZIndex(-2),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100.0),
                height: percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_child((Screen, ImageNode::default(), Node { height: percent(100.0), ..default() }, Visibility::Hidden));
}

fn update(
    sim: Res<SharedSim>,
    cam: Res<CamState>,
    hud: Res<HudState>,
    font: Res<Font>,
    mut images: ResMut<Assets<Image>>,
    mut screen: Single<(&mut ImageNode, &mut Node, &mut Visibility), With<Screen>>,
    mut drawn: Local<Option<Osd>>,
) {
    let (picture, node, vis) = &mut *screen;
    let osd = {
        let c = sim.0.lock().unwrap();
        if !in_goggles(cam.mode, &c, hud.readings) {
            vis.set_if_neq(Visibility::Hidden);
            return;
        }
        let osd = c.whoop_link.as_ref().and_then(|l| l.osd.as_ref()).expect("in the goggles there is one");
        // (It hardly changes: a digit now and then.)
        let same = drawn.as_ref().is_some_and(|d| d.cells == osd.cells && d.cols == osd.cols);
        (!same).then(|| osd.clone())
    };
    vis.set_if_neq(Visibility::Inherited);
    if let Some(osd) = osd {
        // The picture of an analog camera is 4 by 3; a digital one fills the view.
        let (cols, rows) = (osd.cols, osd.rows);
        node.aspect_ratio = Some(if (cols, rows) == ANALOG { 4.0 / 3.0 } else { 16.0 / 9.0 });
        let old = std::mem::replace(&mut picture.image, images.add(image(&osd, &font)));
        images.remove(&old);
        *drawn = Some(osd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(osd: &mut Osd, row: u8, col: u8, text: &[u8]) {
        osd.take(&[&[3, row, col, 0], text].concat());
    }

    /// Betaflight clears, writes and draws: the pilot sees whole screens only.
    #[test]
    fn a_screen_shows_when_it_is_drawn() {
        let mut osd = Osd::new("set vcd_video_system = PAL\nsave\n");
        assert!(!osd.live() && (osd.cols, osd.rows) == (30, 16));
        write(&mut osd, 1, 12, b"AIR65");
        assert_eq!(osd.row(1).trim(), "", "not drawn yet");
        osd.take(&[4]);
        assert!(osd.live());
        assert_eq!(osd.row(1), format!("{:12}{:18}", "", "AIR65"));
        osd.take(&[2]);
        // Off the screen is cut off.
        write(&mut osd, 2, 28, b"LONG");
        write(&mut osd, 99, 0, b"X");
        osd.take(&[4]);
        assert_eq!((osd.row(1).trim(), &osd.row(2)[28..], osd.row(3).trim()), ("", "LO", ""));
        assert_eq!(
            Osd::new("set vcd_video_system = PAL\nset vcd_video_system = HD\n").cols,
            53,
            "the pilot's own is last"
        );
    }

    /// Every letter has a white picture with a black edge, and they are all different.
    #[test]
    fn the_letters_can_be_read() {
        let font = own();
        for c in b'!'..=b'_' {
            let glyph = &font[c as usize];
            assert!(
                glyph.iter().flatten().any(|p| *p == 2) && glyph.iter().flatten().any(|p| *p == 1),
                "{}",
                c as char
            );
            assert!((b'!'..c).all(|other| font[other as usize] != *glyph), "{}", c as char);
        }
        assert!(font[b' ' as usize].iter().flatten().all(|p| *p == 0));
        for sign in [0x01, 0x04, 0x06, 0x07, 0x7B, 0x90, 0x96, 0x97, 0x9A, 0x9C] {
            assert!(font[sign].iter().flatten().any(|p| *p == 2), "{sign:#x}");
        }
        assert_ne!(font[0x90], font[0x95], "a battery that gets empty");
    }

    /// A font file of Betaflight Configurator can take the place of the letters.
    #[test]
    fn a_font_file_is_read() {
        let mut file = String::from("MAX7456\r\n");
        for c in 0..256 {
            for b in 0..64 {
                file += if c == 65 && b == 0 { "00100101\r\n" } else { "01010101\r\n" };
            }
        }
        let font = mcm(&file).unwrap();
        assert_eq!(font[65][0][..4], [1, 2, 0, 0]);
        assert!(font[66].iter().flatten().all(|p| *p == 0));
        assert!(mcm("something else").is_none() && mcm("MAX7456\n0101").is_none());
    }

    /// The goggles are for the FPV view of a quadcopter whose Betaflight draws.
    #[test]
    fn the_goggles_are_on_in_fpv() {
        let mut c = SimCore::new((simulation_aircraft::find("air65").unwrap().params)(), vec![], false, 9002);
        assert!(!in_goggles(CamMode::Fpv, &c, false), "no Betaflight");
        let mut osd = Osd::new("");
        c.whoop_link = Some(Default::default());
        c.whoop_link.as_mut().unwrap().osd = Some(osd.clone());
        assert!(!in_goggles(CamMode::Fpv, &c, false), "it has not drawn yet");
        osd.take(&[4]);
        c.whoop_link.as_mut().unwrap().osd = Some(osd);
        assert!(in_goggles(CamMode::Fpv, &c, false));
        assert!(!in_goggles(CamMode::Chase, &c, false) && !in_goggles(CamMode::LineOfSight, &c, false));
        assert!(!in_goggles(CamMode::Fpv, &c, true), "the pilot wants the readings");
    }

    /// Writes the screen of `SIM001_OSD` (its rows) to `SIM001_PICTURES`, to look at the letters.
    #[test]
    #[ignore = "writes a picture"]
    fn draw_the_letters() {
        let mut osd = Osd::new("");
        for (row, text) in
            ["ABCDEFGHIJKLMNOPQRSTUVWXYZ", "0123456789 .:-+/%!?", "LOW BATTERY  DISARMED"].iter().enumerate()
        {
            write(&mut osd, 1 + 2 * row as u8, 1, text.as_bytes());
        }
        write(&mut osd, 8, 1, &[0x01, 0x04, 0x06, 0x07, 0x0C, 0x0E, 0x7B, 0x7F, 0x9A, 0x9B, 0x9C]);
        write(&mut osd, 10, 1, &[0x90, 0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, b' ', 0x8A, 0x8B, 0x8C, 0x8D, 0x8E]);
        osd.take(&[4]);
        let pixels = paint(&osd, &Font(own()));
        let mut out = format!("P6 {} {} 255\n", osd.cols * W, osd.rows * H).into_bytes();
        pixels.chunks(4).for_each(|p| out.extend(if p[3] == 0 { [90, 120, 160] } else { [p[0], p[1], p[2]] }));
        std::fs::write(format!("{}/letters.ppm", std::env::var("SIM001_PICTURES").unwrap()), out).unwrap();
    }
}

//! What can be seen beyond a real place's square: `maps/<name>/far/`, which is in git with the
//! place's `map.txt` (it is small, and nothing has to be downloaded or built for it). A place
//! without the folder ends at its square.
//!
//! - `far.txt`: two squares of coarse ground, [`FarMeta`];
//! - `height_*.png`, `ground_*.jpg`, `cover_*.png` for each: made by `mapbuild`'s `mapfar`;
//! - `buildings.txt`: the high buildings, as [`crate::read_boxes`] reads them;
//! - `landmarks.txt`: the bridges and towers, written by hand, [`Landmark`].

use super::{Geo, Square, parse_kv};
use std::path::Path;

/// The Earth as light sees it (m): refraction bends it along the ground, so the far shore drops
/// away as on a ball 1/(1 - 0.13) times the size.
pub const OPTICAL_RADIUS: f64 = 6_371_000.0 / (1.0 - 0.13);

/// How far below the tangent plane at home the sea is, `distance` metres away.
pub fn curve(distance: f64) -> f64 {
    distance * distance / (2.0 * OPTICAL_RADIUS)
}

/// A height in `height_*.png` is `value * HEIGHT_STEP + HEIGHT_BASE` metres above sea level.
pub const HEIGHT_STEP: f32 = 0.5;
pub const HEIGHT_BASE: f32 = -10.0;

/// The classes in `cover_*.png`.
pub mod cover {
    pub const WATER: u8 = 0;
    /// Grass, scrub and bare ground.
    pub const OPEN: u8 = 1;
    pub const FOREST: u8 = 2;
    /// Built on: gardens and parks; houses; streets of houses; blocks.
    pub const PARK: u8 = 3;
    pub const LOW: u8 = 4;
    pub const MEDIUM: u8 = 5;
    pub const HIGH: u8 = 6;
}

/// The squares of coarse ground, in metres north and east of home.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FarMeta {
    pub near: Square,
    pub wide: Square,
}

impl FarMeta {
    pub const FILE: &'static str = "far.txt";

    pub fn read(dir: &Path) -> Result<FarMeta, String> {
        let file = dir.join(Self::FILE);
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let kv = parse_kv(&text);
        Ok(FarMeta { near: Square::read(&kv, "near", &file)?, wide: Square::read(&kv, "wide", &file)? })
    }
}

/// A point of a landmark: metres north and east of home, and metres above sea level.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub north: f32,
    pub east: f32,
    pub alt: f32,
    /// The fourth number: a cable's sag to the next point, a post's width.
    pub extra: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bridge {
    pub deck: Vec<Point>,
    pub deck_width: f32,
    pub deck_depth: f32,
    /// `alt` is their top.
    pub towers: Vec<Point>,
    pub width: f32,
    pub leg: f32,
    pub struts: Vec<f32>,
    /// Crossed braces between the legs, rather than portals.
    pub braced: bool,
    pub cable: Vec<Point>,
    pub cable_width: f32,
    pub splay: f32,
    /// The distance between hangers; 0 for none.
    pub hangers: f32,
    /// The distance between piers; 0 for none.
    pub piers: f32,
    /// `alt` is their top, `extra` their width.
    pub posts: Vec<Point>,
    /// Cantilever trusses over the deck: `alt` is the length, `extra` the height.
    pub trusses: Vec<Point>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Upright walls and a flat roof.
    Block,
    /// Round.
    Column,
    /// Upright walls and a pointed roof.
    Spire,
    /// Tapering to a point.
    Pyramid,
    /// Upright, then curving in to a blunt round top.
    Obelisk,
    /// Three legs, pinched at the waist, with three aerials.
    Mast,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bridge(Bridge),
    /// A tower at a point; its foot is on the ground there.
    Tower {
        shape: Shape,
        at: Point,
        height: f32,
        width: f32,
        length: f32,
        /// Degrees true.
        heading: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Landmark {
    pub name: String,
    /// Linear RGB.
    pub colour: [f32; 3],
    /// Its colour as it looks from the place, through all the air between, for a landmark that the
    /// view's own haze would make a wrong colour: it is then drawn without that haze.
    pub seen: Option<[f32; 3]>,
    pub kind: Kind,
}

/// The landmarks of `landmarks.txt`, in metres about `geo`'s home. None if there is no such file.
pub fn read_landmarks(dir: &Path, geo: &Geo) -> Result<Vec<Landmark>, String> {
    let file = dir.join("landmarks.txt");
    let Ok(text) = std::fs::read_to_string(&file) else { return Ok(vec![]) };
    // `[name]`, then its `key=value` lines.
    let mut sections: Vec<(&str, String)> = vec![];
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            sections.push((name, String::new()));
        } else if let Some((_, body)) = sections.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    sections
        .into_iter()
        .map(|(name, body)| landmark(name, &body, geo).map_err(|e| format!("{}: {name}: {e}", file.display())))
        .collect()
}

fn landmark(name: &str, body: &str, geo: &Geo) -> Result<Landmark, String> {
    let kv = parse_kv(body);
    let numbers = |key: &str| -> Result<Vec<f32>, String> {
        let Some(v) = kv.get(key) else { return Ok(vec![]) };
        v.split(',').map(|n| n.trim().parse().map_err(|_| format!("bad value for {key}: {v}"))).collect()
    };
    let number = |key: &str| Ok::<_, String>(numbers(key)?.first().copied());
    let need = |key: &str| number(key)?.ok_or_else(|| format!("missing {key}"));
    // `lat,lon[,alt[,extra]]; ...`
    let points = |key: &str| -> Result<Vec<Point>, String> {
        let Some(v) = kv.get(key) else { return Ok(vec![]) };
        v.split(';')
            .map(|p| {
                let n: Option<Vec<f64>> = p.split(',').map(|n| n.trim().parse().ok()).collect();
                let n = n.filter(|n| n.len() >= 2).ok_or_else(|| format!("bad point in {key}: {}", p.trim()))?;
                let (north, east) = geo.to_ne(n[0], n[1]);
                let or0 = |i: usize| n.get(i).map_or(0.0, |v| *v as f32);
                Ok(Point { north: north as f32, east: east as f32, alt: or0(2), extra: or0(3) })
            })
            .collect()
    };
    let colour = numbers("colour")?;
    let shape = match kv.get("kind").map(String::as_str) {
        Some("bridge") => None,
        Some("block") => Some(Shape::Block),
        Some("column") => Some(Shape::Column),
        Some("spire") => Some(Shape::Spire),
        Some("pyramid") => Some(Shape::Pyramid),
        Some("obelisk") => Some(Shape::Obelisk),
        Some("mast") => Some(Shape::Mast),
        other => return Err(format!("no such kind: {}", other.unwrap_or("(none)"))),
    };
    let kind = match shape {
        Some(shape) => {
            let width = number("width")?.unwrap_or(0.0);
            Kind::Tower {
                shape,
                at: *points("at")?.first().ok_or("missing at")?,
                height: need("height")?,
                width,
                length: number("length")?.unwrap_or(width),
                heading: number("heading")?.unwrap_or(0.0),
            }
        }
        None => {
            let top = number("top")?.unwrap_or(0.0);
            Kind::Bridge(Bridge {
                deck: points("deck")?,
                deck_width: need("deck_width")?,
                deck_depth: need("deck_depth")?,
                towers: points("towers")?.into_iter().map(|t| Point { alt: top, ..t }).collect(),
                width: number("width")?.unwrap_or(0.0),
                leg: number("leg")?.unwrap_or(0.0),
                struts: numbers("struts")?,
                braced: number("braced")?.is_some_and(|b| b != 0.0),
                cable: points("cable")?,
                cable_width: number("cable_width")?.unwrap_or(0.0),
                splay: number("splay")?.unwrap_or(0.0),
                hangers: number("hangers")?.unwrap_or(0.0),
                piers: number("piers")?.unwrap_or(0.0),
                posts: points("posts")?,
                trusses: points("trusses")?,
            })
        }
    };
    let rgb = |c: &[f32]| <[f32; 3]>::try_from(c).ok();
    let (colour, seen) = (rgb(&colour).unwrap_or([0.4; 3]), rgb(&numbers("seen")?));
    Ok(Landmark { name: name.to_string(), colour, seen, kind })
}

/// Where something is seen from home.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    /// Degrees true.
    pub bearing: f64,
    /// Metres.
    pub distance: f64,
    /// Degrees above the horizontal, from `eye` metres above sea level, over the curve of the Earth.
    pub elevation: f64,
}

impl Point {
    pub fn seen_from_home(&self, eye: f32) -> Sight {
        let (n, e) = (self.north as f64, self.east as f64);
        let distance = n.hypot(e);
        let up = self.alt as f64 - eye as f64 - curve(distance);
        Sight {
            bearing: e.atan2(n).to_degrees().rem_euclid(360.0),
            distance,
            elevation: up.atan2(distance).to_degrees(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MapConfig;

    fn berkeley() -> (MapConfig, Vec<Landmark>) {
        let maps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../maps");
        let cfg = MapConfig::load(&maps, "berkeley").unwrap();
        let marks = read_landmarks(&cfg.dir.join("far"), &cfg.geo()).unwrap();
        (cfg, marks)
    }

    fn bridge<'a>(marks: &'a [Landmark], name: &str) -> &'a Bridge {
        match &marks.iter().find(|m| m.name == name).unwrap_or_else(|| panic!("no {name}")).kind {
            Kind::Bridge(b) => b,
            k => panic!("{name} is {k:?}"),
        }
    }

    /// Great-circle distance and first bearing on a sphere, from the coordinates alone.
    fn great_circle(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
        let (a, b) = (from.0.to_radians(), to.0.to_radians());
        let d = (to.1 - from.1).to_radians();
        let c = (a.sin() * b.sin() + a.cos() * b.cos() * d.cos()).acos();
        let bearing = (d.sin() * b.cos()).atan2(a.cos() * b.sin() - a.sin() * b.cos() * d.cos());
        (c * 6_371_000.0, bearing.to_degrees().rem_euclid(360.0))
    }

    /// The Golden Gate from the park: west-south-west, 15 km off, its towers three quarters of a
    /// degree high (one and a half times the moon) and 4.7 degrees apart.
    #[test]
    fn the_golden_gate_stands_where_it_does_from_the_park() {
        let (cfg, marks) = berkeley();
        let gate = bridge(&marks, "Golden Gate Bridge");
        assert_eq!(gate.towers.len(), 2);
        let eye = 12.5;
        let seen: Vec<Sight> = gate.towers.iter().map(|t| t.seen_from_home(eye)).collect();
        for (s, at) in seen.iter().zip([(37.8140, -122.4779), (37.8255, -122.4792)]) {
            let (distance, bearing) = great_circle((cfg.home_lat, cfg.home_lon), at);
            assert!((s.distance / distance - 1.0).abs() < 0.003, "{s:?}, but {distance:.0} m");
            assert!((s.bearing - bearing).abs() < 0.15, "{s:?}, but {bearing:.2} degrees");
            assert!((0.70..0.80).contains(&s.elevation), "{s:?}");
        }
        let apart = seen[1].bearing - seen[0].bearing;
        assert!((4.4..5.0).contains(&apart), "{apart} degrees between the towers");
        // The published main span.
        let (a, b) = (gate.towers[0], gate.towers[1]);
        let span = (a.north - b.north).hypot(a.east - b.east);
        assert!((span - 1280.0).abs() < 10.0, "a main span of {span} m");
        assert!(gate.towers.iter().all(|t| t.alt == 227.0));
    }

    #[test]
    fn the_bay_bridge_has_four_towers_and_one() {
        let (_, marks) = berkeley();
        let (west, east) = (bridge(&marks, "Bay Bridge, west spans"), bridge(&marks, "Bay Bridge, east span"));
        assert_eq!((west.towers.len(), east.towers.len()), (4, 1));
        let span = |i: usize| {
            let (a, b) = (west.towers[i], west.towers[i + 1]);
            (a.north - b.north).hypot(a.east - b.east)
        };
        assert!((span(0) - 704.0).abs() < 12.0 && (span(2) - 704.0).abs() < 12.0, "{} and {}", span(0), span(2));
        // From the south-south-west (the east span) round to the city.
        let bearing = |p: &Point| p.seen_from_home(12.5).bearing;
        assert!((205.0..212.0).contains(&bearing(&east.towers[0])), "{}", bearing(&east.towers[0]));
        assert!(west.towers.iter().all(|t| (209.0..214.0).contains(&bearing(t))));
    }

    #[test]
    fn a_landmark_with_a_mistake_in_it_is_named() {
        let dir = std::env::temp_dir().join(format!("sim001_far_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |text: &str| {
            std::fs::write(dir.join("landmarks.txt"), text).unwrap();
            read_landmarks(&dir, &Geo { lat0: 37.0, lon0: -122.0 })
        };
        let ok = read("# a tower\n[Tower]\nkind=block\nat=37,-122\nheight=10\nwidth=5\n").unwrap();
        let Kind::Tower { at, height, length, .. } = &ok[0].kind else { panic!("{ok:?}") };
        assert_eq!((at.north, at.east, *height, *length), (0.0, 0.0, 10.0, 5.0), "as long as it is wide");
        for (text, why) in [
            ("[Tower]\nkind=windmill\nat=37,-122\nheight=10\n", "windmill"),
            ("[Tower]\nkind=block\nheight=10\n", "at"),
            ("[Tower]\nkind=block\nat=37;-122\nheight=10\n", "at"),
        ] {
            let e = read(text).unwrap_err();
            assert!(e.contains("Tower") && e.contains(why), "{e}");
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_far_shore_is_below_the_horizon_plane() {
        assert!((curve(15_000.0) - 15.4).abs() < 0.2, "{}", curve(15_000.0));
    }
}

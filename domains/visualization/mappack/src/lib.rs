//! Real-world map packs: `maps/<name>/map.txt` (hand-edited site config) and
//! the pack, in the user's data folder (see [`folders`]), made by `domains/visualization/mapbuild` from
//! USGS lidar, NAIP imagery and OSM.
//!
//! Geometry in a pack is in metres north / east of *home* (the pilot box, which is also
//! ArduPilot's home). Heights are metres above mean sea level.

pub mod far;
pub mod folders;
mod town;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
pub use town::{PackBoat, PackBuilding, PackDock, Use, read_boats, read_buildings, read_docks, write_boats};
pub use town::{PackSpot, read_spots, write_buildings, write_docks, write_spots};

const EARTH_R: f64 = 6_378_137.0;

/// `key=value` lines, `#` comments.
fn parse_kv(text: &str) -> HashMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

fn get<T: std::str::FromStr>(kv: &HashMap<String, String>, key: &str, file: &Path) -> Result<T, String> {
    kv.get(key)
        .ok_or_else(|| format!("{}: missing {key}", file.display()))?
        .parse()
        .map_err(|_| format!("{}: bad value for {key}", file.display()))
}

/// The ground station's map of the place, in the pack.
pub const CONSOLE_DIR: &str = "console";

/// The `osm.ID=key=value` lines (more than one can be of the same ID).
fn osm_tags(text: &str) -> Vec<(u64, String, String)> {
    text.lines()
        .filter_map(|l| {
            let (id, tag) = l.trim().strip_prefix("osm.")?.split_once('=')?;
            let (key, value) = tag.split_once('=')?;
            Some((id.trim().parse().ok()?, key.trim().to_string(), value.trim().to_string()))
        })
        .collect()
}

/// A round piece of ground (metres north and east of home).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub north: f32,
    pub east: f32,
    pub radius: f32,
}

/// The `NAME.N=lat,lon,radius` lines.
fn circles(text: &str, name: &str, geo: &Geo) -> Vec<Circle> {
    text.lines()
        .filter_map(|l| {
            let (_, circle) = l.trim().strip_prefix(name)?.strip_prefix('.')?.split_once('=')?;
            let v: Vec<f64> = circle.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let [lat, lon, radius] = v[..] else { return None };
            let (north, east) = geo.to_ne(lat, lon);
            Some(Circle { north: north as f32, east: east as f32, radius: radius as f32 })
        })
        .collect()
}

/// The hand-edited site description.
#[derive(Clone, Debug)]
pub struct MapConfig {
    pub name: String,
    pub dir: PathBuf,
    pub title: String,
    pub center_lat: f64,
    pub center_lon: f64,
    pub size_m: f32,
    pub home_lat: f64,
    pub home_lon: f64,
    pub launch_heading: f32,
    pub tree_min_m: f32,
    pub tree_max_m: f32,
    pub conifer_fraction: f32,
    /// What OpenStreetMap has wrong or leaves out: `osm.ID=key=value` gives the way or relation ID
    /// that tag.
    pub osm_tags: Vec<(u64, String, String)>,
    /// Where the shore is a wall of boulders (`rocks.N=lat,lon,radius`), and where low brush grows in
    /// the grass (`brush.N=lat,lon,radius`).
    pub rocks: Vec<Circle>,
    pub brush: Vec<Circle>,
}

impl MapConfig {
    /// `maps_dir/<name>/map.txt`.
    pub fn load(maps_dir: &Path, name: &str) -> Result<MapConfig, String> {
        let dir = maps_dir.join(name);
        let file = dir.join("map.txt");
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let kv = parse_kv(&text);
        let geo = Geo { lat0: get(&kv, "home_lat", &file)?, lon0: get(&kv, "home_lon", &file)? };
        Ok(MapConfig {
            name: name.to_string(),
            title: kv.get("title").cloned().unwrap_or_else(|| name.to_string()),
            center_lat: get(&kv, "center_lat", &file)?,
            center_lon: get(&kv, "center_lon", &file)?,
            size_m: get(&kv, "size_m", &file)?,
            home_lat: get(&kv, "home_lat", &file)?,
            home_lon: get(&kv, "home_lon", &file)?,
            launch_heading: get(&kv, "launch_heading", &file)?,
            tree_min_m: get(&kv, "tree_min_m", &file).unwrap_or(8.0),
            tree_max_m: get(&kv, "tree_max_m", &file).unwrap_or(20.0),
            conifer_fraction: get(&kv, "conifer_fraction", &file).unwrap_or(0.5),
            osm_tags: osm_tags(&text),
            rocks: circles(&text, "rocks", &geo),
            brush: circles(&text, "brush", &geo),
            dir,
        })
    }

    pub fn geo(&self) -> Geo {
        Geo { lat0: self.home_lat, lon0: self.home_lon }
    }
}

/// Local tangent plane around home (equirectangular; fine over a few km).
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub lat0: f64,
    pub lon0: f64,
}

impl Geo {
    pub fn to_ne(&self, lat: f64, lon: f64) -> (f64, f64) {
        let n = (lat - self.lat0).to_radians() * EARTH_R;
        let e = (lon - self.lon0).to_radians() * EARTH_R * self.lat0.to_radians().cos();
        (n, e)
    }

    pub fn to_ll(&self, north: f64, east: f64) -> (f64, f64) {
        let lat = self.lat0 + (north / EARTH_R).to_degrees();
        let lon = self.lon0 + (east / (EARTH_R * self.lat0.to_radians().cos())).to_degrees();
        (lat, lon)
    }
}

/// A raster covering a square `size_m` wide centred at (`centre_n`, `centre_e`), north-up:
/// row 0 is the north edge, column 0 the west edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Square {
    pub centre_n: f32,
    pub centre_e: f32,
    pub size_m: f32,
    pub px: u32,
}

impl Square {
    pub fn m_per_px(&self) -> f32 {
        self.size_m / self.px as f32
    }

    /// Continuous pixel coordinates (x right, y down) of a point; pixel centres at +0.5.
    pub fn to_px(&self, north: f32, east: f32) -> (f32, f32) {
        let half = self.size_m * 0.5;
        let x = (east - (self.centre_e - half)) / self.m_per_px();
        let y = ((self.centre_n + half) - north) / self.m_per_px();
        (x, y)
    }

    /// (north, east) of a pixel centre.
    pub fn to_ne(&self, x: u32, y: u32) -> (f32, f32) {
        let half = self.size_m * 0.5;
        let m = self.m_per_px();
        (self.centre_n + half - (y as f32 + 0.5) * m, self.centre_e - half + (x as f32 + 0.5) * m)
    }

    pub fn contains(&self, north: f32, east: f32) -> bool {
        let half = self.size_m * 0.5;
        (north - self.centre_n).abs() < half && (east - self.centre_e).abs() < half
    }

    fn write(&self, out: &mut String, prefix: &str) {
        out.push_str(&format!(
            "{prefix}_centre_n={}\n{prefix}_centre_e={}\n{prefix}_size_m={}\n{prefix}_px={}\n",
            self.centre_n, self.centre_e, self.size_m, self.px
        ));
    }

    fn read(kv: &HashMap<String, String>, prefix: &str, file: &Path) -> Result<Square, String> {
        Ok(Square {
            centre_n: get(kv, &format!("{prefix}_centre_n"), file)?,
            centre_e: get(kv, &format!("{prefix}_centre_e"), file)?,
            size_m: get(kv, &format!("{prefix}_size_m"), file)?,
            px: get(kv, &format!("{prefix}_px"), file)?,
        })
    }
}

/// Land cover classes in `landcover.png` (one byte per pixel, on the `wide` square).
pub mod cover {
    pub const GROUND: u8 = 0;
    pub const TREE: u8 = 1;
    pub const WATER: u8 = 2;
    pub const PAVED: u8 = 3;
    pub const BUILDING: u8 = 4;
}

/// The version of the packs: a pack of another one can't be read. Change it with what `mapbuild`
/// writes, or how it makes it.
/// 2: buildings that follow their outlines and have a use, docks and boats.
const FORMAT: u32 = 2;

/// The end of the stamp of a pack that `mapbuild` could not get everything for.
pub const INCOMPLETE: &str = "-incomplete";

/// What the pack of a place is made from: the version of the packs, and its `map.txt`.
pub fn source_stamp(maps_dir: &Path, name: &str) -> std::io::Result<String> {
    let text = std::fs::read(maps_dir.join(name).join("map.txt"))?;
    // FNV-1a.
    let hash = text.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    Ok(format!("f{FORMAT}-{hash:016x}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackState {
    /// There is none that can be flown.
    Missing,
    /// It can be flown, but `mapbuild` would make another now.
    Old,
    Current,
}

/// The state of the pack in `pack` of the place `maps_dir/name`.
pub fn pack_state(maps_dir: &Path, name: &str, pack: &Path) -> PackState {
    let text = std::fs::read_to_string(pack.join(PackMeta::FILE)).unwrap_or_default();
    let made_from = parse_kv(&text).remove("source").unwrap_or_default();
    if source_stamp(maps_dir, name).is_ok_and(|s| s == made_from) {
        PackState::Current
    } else if made_from.starts_with(&format!("f{FORMAT}-")) {
        PackState::Old
    } else {
        PackState::Missing
    }
}

/// What `domains/visualization/mapbuild` wrote, in `pack.txt`.
#[derive(Clone, Debug)]
pub struct PackMeta {
    pub title: String,
    pub home_lat: f64,
    pub home_lon: f64,
    /// Ground elevation at home, metres AMSL.
    pub home_alt: f32,
    pub launch_heading: f32,
    /// `height.f32`: little-endian f32 metres AMSL.
    pub height: Square,
    /// `ortho_wide.jpg` and `landcover.png`.
    pub wide: Square,
    /// `ortho_core.jpg`: the higher-resolution photo around home.
    pub core: Square,
    pub credits: String,
    /// What it was made from (see [`source_stamp`]).
    pub source: String,
}

impl PackMeta {
    pub const FILE: &'static str = "pack.txt";

    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        let mut s = format!(
            "# Written by domains/visualization/mapbuild. Positions are metres north/east of home.\ntitle={}\nhome_lat={}\nhome_lon={}\nhome_alt={}\nlaunch_heading={}\n",
            self.title, self.home_lat, self.home_lon, self.home_alt, self.launch_heading
        );
        self.height.write(&mut s, "height");
        self.wide.write(&mut s, "wide");
        self.core.write(&mut s, "core");
        s.push_str(&format!("credits={}\nsource={}\n", self.credits, self.source));
        std::fs::write(dir.join(Self::FILE), s)
    }

    pub fn read(dir: &Path) -> Result<PackMeta, String> {
        let file = dir.join(Self::FILE);
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let kv = parse_kv(&text);
        Ok(PackMeta {
            title: kv.get("title").cloned().unwrap_or_default(),
            home_lat: get(&kv, "home_lat", &file)?,
            home_lon: get(&kv, "home_lon", &file)?,
            home_alt: get(&kv, "home_alt", &file)?,
            launch_heading: get(&kv, "launch_heading", &file)?,
            height: Square::read(&kv, "height", &file)?,
            wide: Square::read(&kv, "wide", &file)?,
            core: Square::read(&kv, "core", &file)?,
            credits: kv.get("credits").cloned().unwrap_or_default(),
            source: kv.get("source").cloned().unwrap_or_default(),
        })
    }
}

/// A tree grown from the aerial photo's canopy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackTree {
    pub north: f32,
    pub east: f32,
    pub height: f32,
    pub conifer: bool,
    pub shade: u8,
}

pub fn write_trees(path: &Path, trees: &[PackTree]) -> std::io::Result<()> {
    let mut b = Vec::with_capacity(trees.len() * 14);
    for t in trees {
        b.extend_from_slice(&t.north.to_le_bytes());
        b.extend_from_slice(&t.east.to_le_bytes());
        b.extend_from_slice(&t.height.to_le_bytes());
        b.push(t.conifer as u8);
        b.push(t.shade);
    }
    std::fs::write(path, b)
}

pub fn read_trees(path: &Path) -> std::io::Result<Vec<PackTree>> {
    let b = std::fs::read(path)?;
    let f = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    Ok(b.as_chunks::<14>()
        .0
        .iter()
        .enumerate()
        .map(|(k, _)| {
            let i = k * 14;
            PackTree { north: f(i), east: f(i + 4), height: f(i + 8), conifer: b[i + 12] != 0, shade: b[i + 13] }
        })
        .collect())
}

/// An oriented box: a building footprint (from OSM) or the runway.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackBox {
    pub north: f32,
    pub east: f32,
    /// Along `heading`.
    pub length: f32,
    pub width: f32,
    pub height: f32,
    /// Degrees true of the long axis.
    pub heading: f32,
}

/// One box per line: `north east length width height heading`.
pub fn write_boxes(path: &Path, boxes: &[PackBox]) -> std::io::Result<()> {
    let s: String = boxes
        .iter()
        .map(|b| {
            format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.1}\n", b.north, b.east, b.length, b.width, b.height, b.heading)
        })
        .collect();
    std::fs::write(path, s)
}

pub fn read_boxes(path: &Path) -> Vec<PackBox> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let v: Vec<f32> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (v.len() == 6).then(|| PackBox {
                north: v[0],
                east: v[1],
                length: v[2],
                width: v[3],
                height: v[4],
                heading: v[5],
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_can_put_openstreetmap_right() {
        let text = "size_m=5000\nosm.12=building:levels=3\n# osm.13=building=no\nosm.12=building=hotel\n";
        let tag = |k: &str, v: &str| (12, k.to_string(), v.to_string());
        assert_eq!(osm_tags(text), [tag("building:levels", "3"), tag("building", "hotel")]);
    }

    #[test]
    fn a_place_says_where_its_sea_wall_is() {
        let geo = Geo { lat0: 37.0, lon0: -122.0 };
        let text = "rocks.1=37.001,-122,250\n#rocks.2=1,2,3\nbrush.1=37,-122.001,90\nrocks.3=bad\n";
        let r = circles(text, "rocks", &geo);
        assert_eq!(r.len(), 1);
        assert!((r[0].north - 111.0).abs() < 1.0 && r[0].east.abs() < 0.1 && r[0].radius == 250.0, "{r:?}");
        assert!(circles(text, "brush", &geo)[0].east < -80.0);
    }

    #[test]
    fn square_pixel_roundtrip() {
        let s = Square { centre_n: 100.0, centre_e: -50.0, size_m: 1000.0, px: 500 };
        let (n, e) = s.to_ne(10, 20);
        let (x, y) = s.to_px(n, e);
        assert!((x - 10.5).abs() < 1e-3 && (y - 20.5).abs() < 1e-3);
        assert!(s.contains(100.0, -50.0) && !s.contains(700.0, 0.0));
    }

    #[test]
    fn geo_roundtrip() {
        let g = Geo { lat0: 48.57, lon0: -122.69 };
        let (lat, lon) = g.to_ll(1234.0, -567.0);
        let (n, e) = g.to_ne(lat, lon);
        assert!((n - 1234.0).abs() < 1e-6 && (e + 567.0).abs() < 1e-6);
    }

    #[test]
    fn trees_and_boxes_roundtrip() {
        let dir = std::env::temp_dir().join(format!("sim001_pack_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let trees = vec![PackTree { north: 1.0, east: -2.0, height: 30.0, conifer: true, shade: 3 }];
        write_trees(&dir.join("t.bin"), &trees).unwrap();
        assert_eq!(read_trees(&dir.join("t.bin")).unwrap(), trees);
        let boxes = vec![PackBox { north: 5.0, east: 6.0, length: 600.0, width: 20.0, height: 0.0, heading: 345.0 }];
        write_boxes(&dir.join("b.txt"), &boxes).unwrap();
        assert_eq!(read_boxes(&dir.join("b.txt")), boxes);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_pack_is_current_until_its_map_or_the_format_changes() {
        let root = std::env::temp_dir().join(format!("sim001_pack_state_{}", std::process::id()));
        let (maps, pack) = (root.join("maps"), root.join("pack"));
        std::fs::create_dir_all(maps.join("field")).unwrap();
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(maps.join("field/map.txt"), "size_m=5000").unwrap();
        let state = || pack_state(&maps, "field", &pack);
        let made = |source: &str| std::fs::write(pack.join(PackMeta::FILE), format!("source={source}\n")).unwrap();
        assert_eq!(state(), PackState::Missing);
        let source = source_stamp(&maps, "field").unwrap();
        made(&source);
        assert_eq!(state(), PackState::Current);
        // OpenStreetMap was down: it can be flown, and is made again when there is a chance.
        made(&format!("{source}{INCOMPLETE}"));
        assert_eq!(state(), PackState::Old);
        made(&source);
        std::fs::write(maps.join("field/map.txt"), "size_m=6000").unwrap();
        assert_eq!(state(), PackState::Old);
        // Another format can't be read, nor one from before packs had a stamp.
        made("f0-1234");
        assert_eq!(state(), PackState::Missing);
        std::fs::write(pack.join(PackMeta::FILE), "title=Field\n").unwrap();
        assert_eq!(state(), PackState::Missing);
        std::fs::remove_dir_all(root).ok();
    }
}

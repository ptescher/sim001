//! What stands in a pack's town and its marina: `buildings.txt`, `docks.txt` and `boats.txt`, one
//! thing a line.

use crate::PackBox;
use std::path::Path;

/// What a building is for: how it looks, and how high it is when the map does not say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Use {
    #[default]
    House,
    Apartments,
    Hotel,
    /// Offices, and what looks like them: schools, laboratories, public buildings.
    Office,
    Shop,
    /// Industry and storage.
    Warehouse,
    /// A garage, a garden shed.
    Shed,
}

impl Use {
    pub const ALL: [Use; 7] =
        [Use::House, Use::Apartments, Use::Hotel, Use::Office, Use::Shop, Use::Warehouse, Use::Shed];

    pub fn name(self) -> &'static str {
        match self {
            Use::House => "house",
            Use::Apartments => "apartments",
            Use::Hotel => "hotel",
            Use::Office => "office",
            Use::Shop => "shop",
            Use::Warehouse => "warehouse",
            Use::Shed => "shed",
        }
    }

    pub fn named(name: &str) -> Option<Use> {
        Use::ALL.into_iter().find(|u| u.name() == name)
    }

    /// From floor to floor (m).
    pub fn storey(self) -> f32 {
        match self {
            Use::House | Use::Shed => 2.8,
            Use::Apartments | Use::Hotel => 3.0,
            Use::Office => 3.7,
            Use::Shop => 4.2,
            Use::Warehouse => 5.0,
        }
    }
}

/// A box of a building: an L-shaped one has two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackBuilding {
    /// Its height is to the ridge.
    pub shape: PackBox,
    pub used: Use,
    /// Of its gable roof, whose ridge is along the length (degrees). 0 is a flat roof.
    pub pitch: f32,
    /// The boxes of one building have the same number: the same colours, the same floor.
    pub group: u32,
}

/// A stretch of a dock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackDock {
    /// Its height is that of the deck over the water.
    pub shape: PackBox,
    /// It floats. (Else it stands on piles.)
    pub floating: bool,
}

/// A moored boat, its bow towards the shape's heading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackBoat {
    /// Its height is that of its deck over the water.
    pub shape: PackBox,
    pub sail: bool,
}

/// Where a boulder lies, or a bush stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackSpot {
    pub north: f32,
    pub east: f32,
    /// A boulder's radius, a bush's height (m).
    pub size: f32,
}

/// One spot a line: `north east size`.
pub fn write_spots(path: &Path, all: &[PackSpot]) -> std::io::Result<()> {
    std::fs::write(
        path,
        all.iter().map(|s| format!("{:.1} {:.1} {:.2}\n", s.north, s.east, s.size)).collect::<String>(),
    )
}

/// Empty if the pack has no such file.
pub fn read_spots(path: &Path) -> Vec<PackSpot> {
    let spot = |l: &str| {
        let v: Vec<f32> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let [north, east, size] = v[..] else { return None };
        Some(PackSpot { north, east, size })
    };
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(spot).collect()
}

fn numbers(b: &PackBox) -> String {
    format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.1}", b.north, b.east, b.length, b.width, b.height, b.heading)
}

/// The box and the words after it, of each line that starts with a box.
fn lines(path: &Path) -> Vec<(PackBox, Vec<String>)> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let words: Vec<&str> = l.split_whitespace().collect();
            let v: Vec<f32> = words.iter().take(6).filter_map(|x| x.parse().ok()).collect();
            let [north, east, length, width, height, heading] = v[..] else { return None };
            let shape = PackBox { north, east, length, width, height, heading };
            Some((shape, words[6..].iter().map(|w| w.to_string()).collect()))
        })
        .collect()
}

/// One box a line: `north east length width height heading use pitch group`.
pub fn write_buildings(path: &Path, all: &[PackBuilding]) -> std::io::Result<()> {
    let line = |b: &PackBuilding| format!("{} {} {:.0} {}\n", numbers(&b.shape), b.used.name(), b.pitch, b.group);
    std::fs::write(path, all.iter().map(line).collect::<String>())
}

/// Also those of a pack from before format 2, which had the box only: a wide one had a flat roof.
pub fn read_buildings(path: &Path) -> Vec<PackBuilding> {
    lines(path)
        .into_iter()
        .enumerate()
        .map(|(i, (shape, more))| {
            let wide = shape.width > 14.0;
            let word = |k: usize| more.get(k).map(String::as_str);
            PackBuilding {
                shape,
                used: word(0).and_then(Use::named).unwrap_or(if wide { Use::Warehouse } else { Use::House }),
                pitch: word(1).and_then(|p| p.parse().ok()).unwrap_or(if wide { 0.0 } else { 25.0 }),
                group: word(2).and_then(|g| g.parse().ok()).unwrap_or(i as u32),
            }
        })
        .collect()
}

/// One stretch a line: `north east length width height heading floating|piles`.
pub fn write_docks(path: &Path, all: &[PackDock]) -> std::io::Result<()> {
    let line = |d: &PackDock| format!("{} {}\n", numbers(&d.shape), if d.floating { "floating" } else { "piles" });
    std::fs::write(path, all.iter().map(line).collect::<String>())
}

pub fn read_docks(path: &Path) -> Vec<PackDock> {
    let floats = |more: &[String]| more.first().is_none_or(|w| w == "floating");
    lines(path).into_iter().map(|(shape, more)| PackDock { shape, floating: floats(&more) }).collect()
}

/// One boat a line: `north east length width height heading sail|motor`.
pub fn write_boats(path: &Path, all: &[PackBoat]) -> std::io::Result<()> {
    let line = |b: &PackBoat| format!("{} {}\n", numbers(&b.shape), if b.sail { "sail" } else { "motor" });
    std::fs::write(path, all.iter().map(line).collect::<String>())
}

pub fn read_boats(path: &Path) -> Vec<PackBoat> {
    let sails = |more: &[String]| more.first().is_some_and(|w| w == "sail");
    lines(path).into_iter().map(|(shape, more)| PackBoat { shape, sail: sails(&more) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: PackBox = PackBox { north: 5.0, east: -6.5, length: 30.0, width: 12.0, height: 7.25, heading: 345.0 };

    fn file(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("sim001_town_{name}_{}", std::process::id()))
    }

    #[test]
    fn buildings_docks_and_boats_roundtrip() {
        let path = file("roundtrip");
        let buildings: Vec<PackBuilding> = Use::ALL
            .iter()
            .enumerate()
            .map(|(i, &used)| PackBuilding { shape: SHAPE, used, pitch: i as f32, group: 7 })
            .collect();
        write_buildings(&path, &buildings).unwrap();
        assert_eq!(read_buildings(&path), buildings);
        let docks = [true, false].map(|floating| PackDock { shape: SHAPE, floating });
        write_docks(&path, &docks).unwrap();
        assert_eq!(read_docks(&path), docks);
        let boats = [true, false].map(|sail| PackBoat { shape: SHAPE, sail });
        write_boats(&path, &boats).unwrap();
        assert_eq!(read_boats(&path), boats);
        let spots = [PackSpot { north: -3.5, east: 10.0, size: 1.25 }];
        write_spots(&path, &spots).unwrap();
        assert_eq!(read_spots(&path), spots);
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn a_pack_from_before_buildings_had_a_use_can_be_read() {
        let path = file("old");
        std::fs::write(&path, "2500.28 1111.25 173.40 108.54 58.60 350.4\n1 2 10 8 6 0\nnot a building\n").unwrap();
        let b = read_buildings(&path);
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].used, b[0].pitch), (Use::Warehouse, 0.0));
        assert_eq!((b[1].used, b[1].pitch), (Use::House, 25.0));
        assert_ne!(b[0].group, b[1].group);
        assert!(read_docks(&file("none")).is_empty(), "an old pack has no docks");
        std::fs::remove_file(path).ok();
    }
}

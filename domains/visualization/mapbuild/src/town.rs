//! The buildings, from OpenStreetMap's outlines: what each is for, how high it is and how it is
//! roofed, as a few boxes that follow the outline (`footprint`).
//!
//! A building mapped in parts (`building:part`) is its parts: a tower on a wide podium is not a
//! block as wide as the podium and as high as the tower. Most buildings have no height in the map:
//! theirs follows from what they are for and how big they are.

use crate::footprint::{self, Shape};
use crate::osm::{Feature, chance};
use visualization_mappack::{PackBuilding, Use};

/// What the land around a building is used for, by its `landuse` tag.
struct Land {
    shape: Shape,
    used: String,
}

/// Not a solid thing on the ground.
const NOT_BUILT: [&str; 5] = ["no", "roof", "carport", "bridge", "demolished"];

/// The buildings among `features` whose middle is `near` enough.
pub fn buildings(features: &[Feature], near: impl Fn(footprint::Point) -> bool) -> Vec<PackBuilding> {
    let land: Vec<Land> =
        features.iter().filter_map(|f| Some(Land { used: f.tag("landuse")?.to_string(), shape: f.shape()? })).collect();
    let mut parts: Vec<(&Feature, Shape)> = features
        .iter()
        .filter(|f| f.tag("building:part").is_some_and(|p| !NOT_BUILT.contains(&p)))
        // What hangs over the ground is left out.
        .filter(|f| f.number("min_height").is_none_or(|h| h < 0.5) && f.number("building:min_level").is_none())
        .filter_map(|f| Some((f, f.shape()?)))
        .collect();
    let mut out = vec![];
    let mut group = 0;
    for f in features {
        let built = f.tag("building").is_some_and(|b| !NOT_BUILT.contains(&b));
        let Some(shape) = f.shape().filter(|_| built) else { continue };
        let used = use_of(f, shape.area(), &land, shape.centre());
        let own: Vec<(&Feature, Shape)>;
        (own, parts) = parts.into_iter().partition(|(_, s)| shape.contains(middle(s)));
        if !near(shape.centre()) {
            continue;
        }
        let covered: f32 = own.iter().map(|(_, s)| s.area()).sum();
        if covered < 0.9 * shape.area() {
            // The outline's own height is that of its highest part.
            let highest = own.iter().filter_map(|(p, _)| storeys_mapped(p)).fold(0.0, f32::max);
            let mapped = storeys_mapped(f).is_some_and(|s| s > highest) || own.is_empty();
            out.extend(boxes(f, &shape, used, mapped, group, 0.0));
        }
        for (p, s) in &own {
            // Not in one plane with the part it stands on.
            out.extend(boxes(p, s, used, true, group, 0.15));
        }
        group += 1;
    }
    out
}

/// A point inside the outline.
fn middle(s: &Shape) -> footprint::Point {
    let b = footprint::boxes(s, 0.0, false);
    b.first().map_or(s.centre(), |b| (b.north, b.east))
}

fn storeys_mapped(f: &Feature) -> Option<f32> {
    f.number("building:levels").or_else(|| f.number("height").map(|h| h / 3.2)).filter(|s| *s >= 1.0)
}

fn boxes(f: &Feature, shape: &Shape, used: Use, mapped: bool, group: u32, grow: f32) -> Vec<PackBuilding> {
    let area = shape.area();
    let flat = footprint::boxes(shape, 0.0, false);
    let width = flat.iter().map(|b| b.width).fold(0.0, f32::max);
    let pitch = pitch_of(f, used, width);
    let storeys = f.number("building:levels").filter(|s| mapped && *s >= 1.0);
    let height = f.number("height").filter(|h| mapped && *h > 2.0);
    let walls = match (height, storeys) {
        // To the ridge.
        (Some(h), _) => (h - rise(width, pitch)).max(2.2),
        (_, Some(s)) => s * used.storey() + 0.5,
        _ => walls_of(used, area, f.id),
    };
    footprint::boxes(shape, 0.0, pitch > 0.0)
        .into_iter()
        .enumerate()
        .map(|(i, mut b)| {
            b.length += 2.0 * grow;
            b.width += 2.0 * grow;
            // Two flat roofs that overlap (wings at an angle) are not in one plane.
            let step = if pitch > 0.0 { 0.0 } else { 0.04 * i as f32 };
            b.height = walls + rise(b.width, pitch) - step.min(0.4);
            PackBuilding { shape: b, used, pitch, group }
        })
        .collect()
}

/// How high the ridge of a gable is over the eaves.
fn rise(width: f32, pitch: f32) -> f32 {
    width / 2.0 * pitch.to_radians().tan()
}

/// How high the walls of a building are that has no height in the map (m).
fn walls_of(used: Use, area: f32, id: u64) -> f32 {
    let c = chance(id, 1);
    let storeys = match used {
        Use::House => 1.0 + f32::from(c > 0.5),
        Use::Apartments if area > 800.0 => 3.0 + f32::from(c > 0.6),
        Use::Apartments => 2.0 + f32::from(c > 0.5),
        Use::Hotel => 3.0,
        Use::Office => 1.0 + f32::from(c > 0.4) + f32::from(area > 1200.0),
        Use::Shop | Use::Shed => 1.0,
        Use::Warehouse => 1.1 + 0.4 * c + if area > 2000.0 { 0.4 } else { 0.0 },
    };
    storeys * used.storey() + if used == Use::Shed { -0.3 } else { 0.5 }
}

/// The pitch of a building's roof (degrees), 0 if it is flat.
fn pitch_of(f: &Feature, used: Use, width: f32) -> f32 {
    match f.tag("roof:shape") {
        Some("flat") => return 0.0,
        Some("gabled" | "hipped" | "half-hipped" | "pyramidal" | "gambrel") => return 25.0,
        _ => {}
    }
    let c = chance(f.id, 2);
    match used {
        Use::House if width < 15.0 && c > 0.12 => 18.0 + (c * 12.0).round(),
        Use::Shed if c > 0.4 => 15.0,
        Use::Hotel if width < 26.0 => 14.0,
        Use::Apartments if width < 14.0 && c > 0.7 => 18.0,
        Use::Warehouse if (12.0..32.0).contains(&width) && c > 0.6 => 8.0,
        _ => 0.0,
    }
}

fn use_of(f: &Feature, area: f32, land: &[Land], centre: footprint::Point) -> Use {
    let small = |used| if area < 35.0 { Use::Shed } else { used };
    match f.tag("building").unwrap_or("yes") {
        "house" | "detached" | "residential" | "terrace" | "semidetached_house" | "bungalow" | "cabin" => {
            return if area > 450.0 { Use::Apartments } else { Use::House };
        }
        "allotment_house" | "hut" | "farm" | "static_caravan" => return small(Use::House),
        "garage" | "garages" | "shed" | "stable" | "greenhouse" | "kiosk" => return Use::Shed,
        "apartments" | "dormitory" | "mixed_use" => return Use::Apartments,
        "hotel" | "motel" => return Use::Hotel,
        "industrial" | "warehouse" | "hangar" | "manufacture" | "barn" | "boathouse" => return small(Use::Warehouse),
        "retail" | "supermarket" => return Use::Shop,
        "commercial" | "office" | "school" | "public" | "civic" | "government" | "university" | "college"
        | "hospital" | "church" | "community_center" | "theatre" | "radio_studios" | "gymnasium" => {
            return small(Use::Office);
        }
        _ => {}
    }
    if f.tag("tourism") == Some("hotel") {
        return Use::Hotel;
    }
    if f.tag("shop").is_some() || matches!(f.tag("amenity"), Some("restaurant" | "cafe" | "bar" | "fast_food" | "fuel"))
    {
        return small(Use::Shop);
    }
    if f.tag("office").is_some() || f.tag("club").is_some() || f.tag("amenity").is_some() {
        return small(Use::Office);
    }
    match land.iter().find(|l| l.shape.contains(centre)).map(|l| l.used.as_str()) {
        Some("industrial") => small(Use::Warehouse),
        Some("retail") => small(Use::Shop),
        Some("commercial") => small(if area > 700.0 { Use::Office } else { Use::Shop }),
        Some("residential") if area > 300.0 => Use::Apartments,
        _ if area < 300.0 => small(Use::House),
        _ if area < 700.0 => Use::Apartments,
        _ => Use::Warehouse,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feature(id: u64, tags: &[(&str, &str)], ring: &[footprint::Point]) -> Feature {
        let tags = tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Feature { id, tags, lines: vec![ring.to_vec()], closed: true }
    }

    fn rect(n: f32, e: f32, dn: f32, de: f32) -> Vec<footprint::Point> {
        vec![(n, e), (n + dn, e), (n + dn, e + de), (n, e + de)]
    }

    /// The box that stood beside Albany Hill: an outline round two towers and the deck between
    /// them, with the towers' 18 storeys on all of it.
    #[test]
    fn a_tower_on_a_podium_is_not_a_block_as_wide_as_the_podium() {
        let all = [
            feature(1, &[("building", "apartments"), ("building:levels", "18")], &rect(0.0, 0.0, 150.0, 100.0)),
            feature(2, &[("building:part", "yes"), ("building:levels", "2")], &rect(0.0, 0.0, 150.0, 100.0)),
            feature(3, &[("building:part", "yes"), ("building:levels", "18")], &rect(0.0, 75.0, 150.0, 25.0)),
        ];
        let b = buildings(&all, |_| true);
        assert_eq!(b.len(), 2, "{b:?}");
        assert!(b.iter().all(|x| x.used == Use::Apartments && x.group == b[0].group), "{b:?}");
        let tall: Vec<_> = b.iter().filter(|b| b.shape.height > 20.0).collect();
        assert_eq!(tall.len(), 1);
        assert!((tall[0].shape.width - 25.0).abs() < 0.5 && tall[0].shape.height > 50.0, "{:?}", tall[0]);
    }

    #[test]
    fn what_a_part_leaves_of_the_outline_is_lower() {
        let all = [
            feature(1, &[("building", "office"), ("building:levels", "7")], &rect(0.0, 0.0, 80.0, 50.0)),
            feature(2, &[("building:part", "yes"), ("building:levels", "7")], &rect(0.0, 0.0, 20.0, 50.0)),
        ];
        let b = buildings(&all, |_| true);
        assert_eq!(b.len(), 2);
        assert!(b[0].shape.height < 13.0 && b[1].shape.height > 25.0, "{b:?}");
    }

    #[test]
    fn a_building_is_what_its_tags_the_land_and_its_size_say() {
        let used = |tags: &[(&str, &str)], size: f32| {
            let mut all = vec![feature(1, &[("landuse", "industrial")], &rect(500.0, 0.0, 300.0, 300.0))];
            all.push(feature(2, tags, &rect(0.0, 0.0, size, size)));
            buildings(&all, |_| true)[0].used
        };
        assert_eq!(used(&[("building", "yes")], 12.0), Use::House);
        assert_eq!(used(&[("building", "yes")], 4.0), Use::Shed);
        assert_eq!(used(&[("building", "yes")], 40.0), Use::Warehouse);
        assert_eq!(used(&[("building", "retail")], 30.0), Use::Shop);
        assert_eq!(used(&[("building", "yes"), ("shop", "books")], 20.0), Use::Shop);
        assert_eq!(used(&[("building", "hotel")], 20.0), Use::Hotel);
        let all = [
            feature(1, &[("landuse", "industrial")], &rect(-50.0, -50.0, 300.0, 300.0)),
            feature(2, &[("building", "yes")], &rect(0.0, 0.0, 15.0, 15.0)),
        ];
        assert_eq!(buildings(&all, |_| true)[0].used, Use::Warehouse, "on industrial land");
    }

    #[test]
    fn a_canopy_and_what_is_far_away_are_left_out() {
        let all = [
            feature(1, &[("building", "roof")], &rect(0.0, 0.0, 10.0, 10.0)),
            feature(2, &[("building", "house")], &rect(900.0, 0.0, 10.0, 10.0)),
        ];
        assert!(buildings(&all, |p| p.0 < 500.0).is_empty());
    }

    #[test]
    fn the_height_of_the_map_is_to_the_ridge() {
        let all = [feature(
            1,
            &[("building", "house"), ("height", "7.5"), ("roof:shape", "gabled")],
            &rect(0.0, 0.0, 14.0, 9.0),
        )];
        let b = buildings(&all, |_| true);
        assert!((b[0].shape.height - 7.5).abs() < 0.01 && b[0].pitch == 25.0, "{b:?}");
    }
}

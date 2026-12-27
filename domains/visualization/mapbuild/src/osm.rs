//! OpenStreetMap's features in the pack's coordinates: their tags, and their lines or outlines.

use crate::footprint::{Point, Shape};
use std::collections::HashMap;
use visualization_mappack::Geo;

/// A way or a relation.
#[derive(Clone, Debug, Default)]
pub struct Feature {
    pub id: u64,
    pub tags: HashMap<String, String>,
    /// The line of a way, or the closed lines of a relation, without the first point again at the end.
    pub lines: Vec<Vec<Point>>,
    /// The lines are closed.
    pub closed: bool,
}

impl Feature {
    pub fn tag(&self, key: &str) -> Option<&str> {
        self.tags.get(key).map(String::as_str)
    }

    pub fn number(&self, key: &str) -> Option<f32> {
        self.tag(key)?.trim_end_matches('m').trim().parse().ok()
    }

    pub fn shape(&self) -> Option<Shape> {
        let ok = self.closed && !self.lines.is_empty() && self.lines.iter().all(|l| l.len() >= 3);
        ok.then(|| Shape { rings: self.lines.clone() })
    }
}

/// The features of an answer of Overpass, with the place's own `tags` (`MapConfig::osm_tags`) put
/// over theirs.
pub fn features(elements: &[serde_json::Value], geo: &Geo, tags: &[(u64, String, String)]) -> Vec<Feature> {
    elements
        .iter()
        .filter_map(|el| {
            let id = el["id"].as_u64()?;
            let mut all: HashMap<String, String> = el["tags"]
                .as_object()?
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect();
            all.extend(tags.iter().filter(|t| t.0 == id).map(|t| (t.1.clone(), t.2.clone())));
            let lines = match el["members"].as_array() {
                Some(m) => rings(m.iter().filter(|m| m["type"] == "way").map(|m| line(&m["geometry"], geo)).collect()),
                None => vec![line(&el["geometry"], geo)],
            };
            let closed = el["members"].is_array() || lines[0].len() > 3 && lines[0].first() == lines[0].last();
            let lines: Vec<Vec<Point>> = lines
                .into_iter()
                .map(|mut l| {
                    if closed && l.first() == l.last() {
                        l.pop();
                    }
                    l
                })
                .filter(|l| l.len() >= 2)
                .collect();
            (!lines.is_empty()).then_some(Feature { id, tags: all, lines, closed })
        })
        .collect()
}

fn line(geometry: &serde_json::Value, geo: &Geo) -> Vec<Point> {
    let point = |p: &serde_json::Value| Some(geo.to_ne(p["lat"].as_f64()?, p["lon"].as_f64()?));
    let points = geometry.as_array().into_iter().flatten().filter_map(point);
    points.map(|(n, e)| (n as f32, e as f32)).collect()
}

/// The ways of a relation put end to end into closed lines.
fn rings(mut ways: Vec<Vec<Point>>) -> Vec<Vec<Point>> {
    let mut out = vec![];
    while let Some(mut ring) = ways.pop() {
        while ring.first() != ring.last() {
            let end = ring.last().copied();
            let Some(i) = ways.iter().position(|w| w.first().copied() == end || w.last().copied() == end) else {
                break;
            };
            let mut next = ways.swap_remove(i);
            if next.first().copied() != end {
                next.reverse();
            }
            ring.extend(next.into_iter().skip(1));
        }
        if ring.len() > 3 && ring.first() == ring.last() {
            out.push(ring);
        }
    }
    out
}

/// A number in [0, 1) that is always the same for the same `id`.
pub fn chance(id: u64, salt: u64) -> f32 {
    let mut x = id.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relation_is_its_ways_put_together_and_its_courtyard() {
        let geo = Geo { lat0: 0.0, lon0: 0.0 };
        let at = |n: f64, e: f64| {
            let (lat, lon) = geo.to_ll(n, e);
            serde_json::json!({"lat": lat, "lon": lon})
        };
        let way = |p: &[(f64, f64)]| {
            let g: Vec<_> = p.iter().map(|p| at(p.0, p.1)).collect();
            serde_json::json!({"type": "way", "role": "outer", "geometry": g})
        };
        let el = serde_json::json!({"type": "relation", "id": 5, "tags": {"building": "yes"}, "members": [
            way(&[(0.0, 0.0), (40.0, 0.0), (40.0, 40.0)]),
            way(&[(0.0, 0.0), (0.0, 40.0), (40.0, 40.0)]),
            way(&[(10.0, 10.0), (30.0, 10.0), (30.0, 30.0), (10.0, 30.0), (10.0, 10.0)]),
        ]});
        let f = features(&[el], &geo, &[(5, "building".into(), "hotel".into())]);
        assert_eq!(f[0].tag("building"), Some("hotel"), "the place's own tag wins");
        let s = f[0].shape().unwrap();
        assert_eq!(s.rings.len(), 2);
        assert!((s.area() - 1200.0).abs() < 1.0, "{}", s.area());
        assert!(!s.contains((20.0, 20.0)) && s.contains((5.0, 20.0)));
    }
}

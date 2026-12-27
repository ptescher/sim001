//! The land beyond a real place's square, as far as you can see: `maps/<name>/far/` (see
//! `visualization_mappack::far`). Only to look at: the physics' ground ends at the square.
//!
//! The sea and the land out there follow the curve of the Earth, so a far shore is hidden up to
//! where it would be. The place's own square stays flat, as its pack is.

use crate::terrain;
use std::path::Path;
use std::sync::OnceLock;
use visualization_mappack::far::{self as pack, FarMeta, HEIGHT_BASE, HEIGHT_STEP, Landmark, cover};
use visualization_mappack::{Geo, PackBox, Square, read_boxes};

/// The bed of the far water, above sea level (m).
const SEA_BED: f32 = -6.0;
/// The curve of the Earth sets in over this distance from the edge of the place's square (m).
const CURVE_IN: f32 = 1000.0;

/// One square of coarse ground.
pub struct Layer {
    pub sq: Square,
    /// Metres above sea level.
    height: Vec<f32>,
    cover: Vec<u8>,
    /// Its colour from above (sRGB).
    pub photo: image::RgbImage,
}

impl Layer {
    fn load(dir: &Path, name: &str, sq: Square) -> Result<Layer, String> {
        let open = |file: String| {
            let img = image::open(dir.join(&file)).map_err(|e| format!("{file}: {e}"))?;
            if (img.width(), img.height()) != (sq.px, sq.px) {
                return Err(format!("{file} is {} px wide, not {}", img.width(), sq.px));
            }
            Ok(img)
        };
        let height = open(format!("height_{name}.png"))?.into_luma16();
        Ok(Layer {
            sq,
            height: height
                .pixels()
                .map(|p| if p.0[0] == 0 { SEA_BED } else { p.0[0] as f32 * HEIGHT_STEP + HEIGHT_BASE })
                .collect(),
            cover: open(format!("cover_{name}.png"))?.into_luma8().into_raw(),
            photo: open(format!("ground_{name}.jpg"))?.into_rgb8(),
        })
    }

    fn height(&self, north: f32, east: f32) -> f32 {
        let n = self.sq.px as usize;
        let (x, y) = self.sq.to_px(north, east);
        let (fx, fy) = ((x - 0.5).clamp(0.0, n as f32 - 1.001), (y - 0.5).clamp(0.0, n as f32 - 1.001));
        let (i, j) = (fx as usize, fy as usize);
        let (tx, ty) = (fx - i as f32, fy - j as f32);
        let h = |i: usize, j: usize| self.height[j * n + i];
        let top = h(i, j) + (h(i + 1, j) - h(i, j)) * tx;
        let bot = h(i, j + 1) + (h(i + 1, j + 1) - h(i, j + 1)) * tx;
        top + (bot - top) * ty
    }

    fn cover(&self, north: f32, east: f32) -> u8 {
        let (x, y) = self.sq.to_px(north, east);
        let n = self.sq.px;
        self.cover[(y as u32).min(n - 1) as usize * n as usize + (x as u32).min(n - 1) as usize]
    }

    /// Whether the square holds a point, with a pixel to spare.
    pub fn holds(&self, north: f32, east: f32) -> bool {
        let half = self.sq.size_m * 0.5 - self.sq.m_per_px();
        (north - self.sq.centre_n).abs() < half && (east - self.sq.centre_e).abs() < half
    }
}

pub struct Far {
    pub near: Layer,
    pub wide: Layer,
    pub buildings: Vec<PackBox>,
    pub landmarks: Vec<Landmark>,
    /// Half the width of the square round home that the place itself fills.
    pub half: f32,
}

impl Far {
    /// The far scenery in `dir`, round a place `half` metres to its edges.
    pub fn load(dir: &Path, geo: &Geo, half: f32) -> Result<Far, String> {
        let meta = FarMeta::read(dir)?;
        Ok(Far {
            near: Layer::load(dir, "near", meta.near)?,
            wide: Layer::load(dir, "wide", meta.wide)?,
            buildings: read_boxes(&dir.join("buildings.txt")),
            landmarks: pack::read_landmarks(dir, geo)?,
            half,
        })
    }

    pub fn layer(&self, north: f32, east: f32) -> &Layer {
        if self.near.holds(north, east) { &self.near } else { &self.wide }
    }

    /// The ground, metres above sea level (under the sea: below it).
    pub fn ground(&self, north: f32, east: f32) -> f32 {
        self.layer(north, east).height(north, east)
    }

    /// What covers it (`visualization_mappack::far::cover`).
    pub fn cover(&self, north: f32, east: f32) -> u8 {
        if self.wide.holds(north, east) { self.layer(north, east).cover(north, east) } else { cover::WATER }
    }

    /// What covers a point of the finer square.
    pub fn near_cover(&self, north: f32, east: f32) -> u8 {
        self.near.cover(north, east)
    }

    /// How wooded a point is, 0 to 1: in patches, as woods are, down the canyons and between the
    /// clusters of houses. The land cover says where trees can be, the photo where it is dark with
    /// them.
    pub fn woods(&self, north: f32, east: f32) -> f32 {
        // The photo is as dark as this (sRGB) half way into a wood.
        let edge = match self.cover(north, east) {
            cover::FOREST => 104.0,
            cover::PARK | cover::LOW => 92.0,
            cover::OPEN => 78.0,
            _ => return 0.0,
        };
        let layer = self.layer(north, east);
        let (x, y) = layer.sq.to_px(north, east);
        let n = layer.sq.px - 1;
        let [r, g, b] = layer.photo.get_pixel((x as u32).min(n), (y as u32).min(n)).0.map(f32::from);
        let dark = edge - (2.0 * r + 5.0 * g + b) / 8.0;
        let ragged = 40.0 * (terrain::fbm(north / 260.0, east / 260.0, 2) - 0.5);
        terrain::smoothstep(-8.0, 8.0, dark + ragged)
    }

    /// How far a point is outside the place's square (m); 0 or less inside.
    pub fn outside(&self, north: f32, east: f32) -> f32 {
        north.abs().max(east.abs()) - self.half
    }

    /// How far the curve of the Earth takes a point below the plane of the place's square (m).
    pub fn drop(&self, north: f32, east: f32) -> f32 {
        let t = terrain::smoothstep(0.0, CURVE_IN, self.outside(north, east));
        pack::curve(north.hypot(east) as f64) as f32 * t
    }
}

/// The far scenery of the place being flown. None at a place that has none: it ends at its square.
pub fn of_site() -> Option<&'static Far> {
    static FAR: OnceLock<Option<Far>> = OnceLock::new();
    FAR.get_or_init(|| {
        let site = terrain::real()?;
        let dir = terrain::map_dir().map(|d| d.join("far")).filter(|d| d.join(FarMeta::FILE).exists())?;
        let geo = Geo { lat0: site.meta.home_lat, lon0: site.meta.home_lon };
        // Something wrong with it is no reason not to fly.
        Far::load(&dir, &geo, terrain::half_size())
            .inspect_err(|e| eprintln!("no far scenery: {}: {e}", dir.display()))
            .ok()
    })
    .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use visualization_mappack::MapConfig;

    fn maps() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../maps")
    }

    fn berkeley() -> (Geo, Far) {
        let cfg = MapConfig::load(&maps(), "berkeley").unwrap();
        (cfg.geo(), Far::load(&cfg.dir.join("far"), &cfg.geo(), 2552.0).unwrap())
    }

    /// The Berkeley hills are neither bare nor one even wood: patches of each, and hardly a tree over
    /// downtown San Francisco.
    #[test]
    fn the_woods_are_in_patches() {
        let (_, far) = berkeley();
        let share = |n: std::ops::Range<i32>, e: std::ops::Range<i32>, of: fn(f32) -> bool| {
            let at: Vec<f32> = n
                .step_by(60)
                .flat_map(|n| e.clone().step_by(60).map(move |e| (n as f32, e as f32)))
                .map(|(n, e)| far.woods(n, e))
                .collect();
            at.iter().filter(|w| of(**w)).count() as f32 / at.len() as f32
        };
        let (dense, bare) = (share(-1000..5000, 6500..9500, |w| w > 0.8), share(-1000..5000, 6500..9500, |w| w < 0.2));
        assert!((0.3..0.7).contains(&dense), "{dense} of the hills is dense wood");
        assert!((0.2..0.6).contains(&bare), "{bare} of the hills has none");
        assert!(share(-9500..-8500, -7500..-6500, |w| w > 0.2) < 0.1, "downtown San Francisco");
    }

    /// Known heights, in metres above sea level.
    #[test]
    fn the_hills_round_the_bay_are_as_high_as_they_are() {
        let (geo, far) = berkeley();
        for (name, lat, lon, low, high) in [
            ("Twin Peaks", 37.7525, -122.4476, 250.0, 285.0),
            ("Mount Tamalpais", 37.9292, -122.5777, 680.0, 790.0),
            ("Angel Island", 37.8609, -122.4300, 200.0, 245.0),
            ("Yerba Buena Island", 37.8100, -122.3660, 70.0, 110.0),
            ("Alcatraz", 37.8267, -122.4230, 25.0, 45.0),
            ("Grizzly Peak", 37.8817, -122.2330, 480.0, 545.0),
            ("Mount Diablo", 37.8816, -121.9142, 1000.0, 1180.0),
            ("the Golden Gate", 37.8198, -122.4786, -10.0, -1.0),
            ("the bay under the Bay Bridge", 37.7932, -122.3832, -10.0, -1.0),
        ] {
            let (n, e) = geo.to_ne(lat, lon);
            let h = far.ground(n as f32, e as f32);
            assert!((low..=high).contains(&h), "{name}: {h} m");
        }
    }

    #[test]
    fn the_places_own_square_stays_flat() {
        let (_, far) = berkeley();
        for (n, e) in [(0.0, 0.0), (2552.0, -2552.0), (-2000.0, 2551.0)] {
            assert_eq!(far.drop(n, e), 0.0);
        }
        assert!((far.drop(-6500.0, -13900.0) - 16.1).abs() < 0.3, "{}", far.drop(-6500.0, -13900.0));
        // It never jumps, nor turns back up.
        let mut last = 0.0;
        for k in 0..400 {
            let d = far.drop(-2500.0 - 10.0 * k as f32, 0.0);
            assert!((0.0..0.1).contains(&(d - last)), "{last} to {d}");
            last = d;
        }
    }

    #[test]
    fn a_place_without_far_scenery_has_none() {
        assert!(!maps().join("cypress/far").exists());
        let geo = Geo { lat0: 0.0, lon0: 0.0 };
        assert!(Far::load(&maps().join("cypress/far"), &geo, 2500.0).is_err(), "an error, not a crash");
        assert!(of_site().is_none(), "the Alpine Valley");
    }

    #[test]
    fn san_francisco_has_its_towers() {
        let (geo, far) = berkeley();
        let (n, e) = geo.to_ne(37.79, -122.40);
        let near = |b: &&PackBox| (b.north - n as f32).hypot(b.east - e as f32) < 1500.0;
        assert!(far.buildings.iter().filter(near).filter(|b| b.height > 100.0).count() > 50);
    }
}

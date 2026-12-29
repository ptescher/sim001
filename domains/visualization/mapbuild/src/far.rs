//! mapfar: the scenery beyond a real place's square, from free public data.
//!
//!   cargo run --release -p visualization_mapbuild --bin mapfar -- <map name>
//!
//! Reads `maps/<name>/map.txt` and the two squares in `maps/<name>/far/far.txt`, and writes beside
//! the latter, for each square, the ground's height (USGS 3DEP), its colour (USGS imagery) and what
//! covers it (USGS / MRLC NLCD); and the buildings of 30 m and more (OpenStreetMap). They are small
//! and go into git, so a place that has them needs no other download. The answers are kept in the
//! tile cache of the map packs (`SIM001_MAPS`). See `visualization_mappack::far` for the format.

use image::{GrayImage, ImageBuffer, Luma, RgbImage};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use visualization_mappack::far::{FarMeta, HEIGHT_BASE, HEIGHT_STEP, cover};
use visualization_mappack::{Geo, MapConfig, PackBox, Square, folders, write_boxes};

const UA: &str = "sim001-mapbuild/0.1 (flight simulator map builder)";
const DEM: &str = "https://elevation.nationalmap.gov/arcgis/rest/services/3DEPElevation/ImageServer/exportImage";
const IMAGERY: &str = "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/export";
const NLCD: &str = "https://www.mrlc.gov/geoserver/mrlc_display/NLCD_2021_Land_Cover_L48/wms";
const OVERPASS: &str = "https://overpass-api.de/api/interpreter";

/// Water has this height in the raster: the lowest value there is, well under the sea.
const UNDER_WATER: u16 = 0;

fn main() {
    let args = cli::args(&cli::doc(include_str!("far.rs")));
    let Some(name) = args.get(1) else {
        eprintln!("usage: mapfar <map name>   (a directory in maps/ with a map.txt and far/far.txt)");
        std::process::exit(2);
    };
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).expect("the checkout");
    if let Err(e) = build(&checkout.join("maps"), name) {
        eprintln!("mapfar: {e}");
        std::process::exit(1);
    }
}

type Answer = Result<ureq::http::Response<ureq::Body>, Box<ureq::Error>>;

struct Fetch {
    cache: PathBuf,
    agent: ureq::Agent,
}

impl Fetch {
    /// The answer to a request, kept under `name`. One try: whoever runs this can run it again.
    fn get(&self, name: &str, ask: impl Fn(&ureq::Agent) -> Answer) -> Result<Vec<u8>, String> {
        let file = self.cache.join(name);
        if let Ok(b) = std::fs::read(&file) {
            return Ok(b);
        }
        println!("fetching {name}");
        let mut b = vec![];
        let answer = ask(&self.agent).map_err(|e| format!("{name}: {e}"))?;
        answer.into_body().into_reader().read_to_end(&mut b).map_err(|e| format!("{name}: {e}"))?;
        if b.starts_with(b"{\"error\"") || b.starts_with(b"<?xml") {
            return Err(format!("{name}: {}", String::from_utf8_lossy(&b[..b.len().min(300)])));
        }
        std::fs::write(&file, &b).map_err(|e| e.to_string())?;
        Ok(b)
    }
}

/// The lat/lon box round a square, and its picture's size in pixels (square in degrees, as the
/// ArcGIS servers want it).
struct Bounds {
    lat0: f64,
    lon0: f64,
    lat1: f64,
    lon1: f64,
    w: u32,
    h: u32,
}

impl Bounds {
    fn of(sq: &Square, geo: &Geo) -> Bounds {
        let (n, e, half) =
            (sq.centre_n as f64, sq.centre_e as f64, sq.size_m as f64 * 0.5 + 2.0 * sq.m_per_px() as f64);
        let (lat0, lon0) = geo.to_ll(n - half, e - half);
        let (lat1, _) = geo.to_ll(n + half, e);
        let step = sq.m_per_px() as f64 / 111_320.0;
        let (w, h) = (((geo.to_ll(n, e + half).1 - lon0) / step).ceil(), ((lat1 - lat0) / step).ceil());
        Bounds { lat0: lat1 - h * step, lon0, lat1, lon1: lon0 + w * step, w: w as u32, h: h as u32 }
    }

    fn arcgis(&self) -> String {
        format!(
            "bbox={:.6},{:.6},{:.6},{:.6}&bboxSR=4326&imageSR=4326&size={},{}&f=image",
            self.lon0, self.lat0, self.lon1, self.lat1, self.w, self.h
        )
    }

    /// The pixel a point is in.
    fn px(&self, lat: f64, lon: f64) -> (u32, u32) {
        let x = (lon - self.lon0) / (self.lon1 - self.lon0) * self.w as f64;
        let y = (self.lat1 - lat) / (self.lat1 - self.lat0) * self.h as f64;
        ((x.max(0.0) as u32).min(self.w - 1), (y.max(0.0) as u32).min(self.h - 1))
    }
}

/// The class of a colour of the NLCD's legend.
fn class(rgb: [u8; 3]) -> u8 {
    const LEGEND: [([u8; 3], u8); 16] = [
        ([70, 107, 159], cover::WATER),
        ([222, 197, 197], cover::PARK),
        ([217, 146, 130], cover::LOW),
        ([235, 0, 0], cover::MEDIUM),
        ([171, 0, 0], cover::HIGH),
        ([179, 172, 159], cover::OPEN),
        ([104, 171, 95], cover::FOREST),
        ([28, 95, 44], cover::FOREST),
        ([181, 197, 143], cover::FOREST),
        ([204, 184, 121], cover::OPEN),
        ([223, 223, 194], cover::OPEN),
        ([220, 217, 57], cover::OPEN),
        ([171, 108, 40], cover::OPEN),
        ([184, 217, 235], cover::OPEN),
        ([108, 159, 184], cover::OPEN),
        // Beyond the survey: the ocean.
        ([255, 255, 255], cover::WATER),
    ];
    let off = |c: &[u8; 3]| (0..3).map(|k| (c[k] as i32 - rgb[k] as i32).pow(2)).sum::<i32>();
    LEGEND.iter().min_by_key(|(c, _)| off(c)).map(|(_, k)| *k).unwrap()
}

fn build(maps: &Path, name: &str) -> Result<(), String> {
    let cfg = MapConfig::load(maps, name)?;
    let (dir, geo) = (cfg.dir.join("far"), cfg.geo());
    let meta = FarMeta::read(&dir)?;
    let fetch = Fetch {
        cache: folders::cache_dir().join("far").join(name),
        agent: ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(180)))
            .user_agent(UA)
            .build()
            .into(),
    };
    std::fs::create_dir_all(&fetch.cache).map_err(|e| e.to_string())?;
    for (what, sq) in [("near", &meta.near), ("wide", &meta.wide)] {
        ground(&fetch, &dir, what, sq, &geo)?;
    }
    let boxes = buildings(&fetch, &meta.near, &geo)?;
    println!("{} buildings of 30 m and more", boxes.len());
    write_boxes(&dir.join("buildings.txt"), &boxes).map_err(|e| e.to_string())
}

fn ground(fetch: &Fetch, dir: &Path, what: &str, sq: &Square, geo: &Geo) -> Result<(), String> {
    let b = Bounds::of(sq, geo);
    let tiff = fetch.get(&format!("{what}_dem.tif"), |a| {
        a.get(&format!(
            "{DEM}?{}&format=tiff&pixelType=F32&noDataInterpretation=esriNoDataMatchAny&compression=None&interpolation=RSP_BilinearInterpolation",
            b.arcgis()
        ))
        .call()
        .map_err(Box::new)
    })?;
    let mut dec = tiff::decoder::Decoder::new(std::io::Cursor::new(&tiff)).map_err(|e| format!("elevation: {e}"))?;
    let tiff::decoder::DecodingResult::F32(dem) = dec.read_image().map_err(|e| format!("elevation: {e}"))? else {
        return Err("elevation isn't float32".into());
    };
    if dem.len() != (b.w * b.h) as usize {
        return Err(format!("{} heights, not {}x{}", dem.len(), b.w, b.h));
    }
    let picture = |name: String, url: String| -> Result<RgbImage, String> {
        let bytes = fetch.get(&name, |a| a.get(&url).call().map_err(Box::new))?;
        let img = image::load_from_memory(&bytes).map_err(|e| format!("{name}: {e}"))?.into_rgb8();
        if img.dimensions() != (b.w, b.h) {
            return Err(format!("{name} is {:?}, not {}x{}", img.dimensions(), b.w, b.h));
        }
        Ok(img)
    };
    let photo = picture(format!("{what}_photo.png"), format!("{IMAGERY}?{}&format=png", b.arcgis()))?;
    let land = picture(
        format!("{what}_nlcd.png"),
        format!(
            "{NLCD}?service=WMS&version=1.1.1&request=GetMap&layers=NLCD_2021_Land_Cover_L48&styles=&srs=EPSG:4326&bbox={:.6},{:.6},{:.6},{:.6}&width={}&height={}&format=image/png",
            b.lon0, b.lat0, b.lon1, b.lat1, b.w, b.h
        ),
    )?;
    let mut height = ImageBuffer::<Luma<u16>, Vec<u16>>::new(sq.px, sq.px);
    let mut classes = GrayImage::new(sq.px, sq.px);
    let mut colour = RgbImage::new(sq.px, sq.px);
    for y in 0..sq.px {
        for x in 0..sq.px {
            let (north, east) = sq.to_ne(x, y);
            let (lat, lon) = geo.to_ll(north as f64, east as f64);
            let (i, j) = b.px(lat, lon);
            let h = dem[(j * b.w + i) as usize];
            let h = if h.is_finite() && (-100.0..5000.0).contains(&h) { h } else { 0.0 };
            // What is built on but at the sea's level is a bridge, not land.
            let class = if h < 0.5 { cover::WATER } else { class(land.get_pixel(i, j).0) };
            let mut c = photo.get_pixel(i, j).0;
            // The photo has no picture (white) of some land's edge, and the sea does the water.
            if class == cover::WATER || c.iter().all(|v| *v > 250) {
                c = [104, 104, 92];
            }
            let step = ((h - HEIGHT_BASE) / HEIGHT_STEP).round().max(1.0) as u16;
            height.put_pixel(x, y, Luma([if class == cover::WATER { UNDER_WATER } else { step }]));
            classes.put_pixel(x, y, Luma([class]));
            colour.put_pixel(x, y, image::Rgb(c));
        }
    }
    let save = |r: image::ImageResult<()>| r.map_err(|e| e.to_string());
    save(height.save(dir.join(format!("height_{what}.png"))))?;
    save(classes.save(dir.join(format!("cover_{what}.png"))))?;
    let file = std::fs::File::create(dir.join(format!("ground_{what}.jpg"))).map_err(|e| e.to_string())?;
    save(image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 82).encode_image(&colour))
}

/// The buildings of 30 m and more in a square, as boxes, the highest first.
fn buildings(fetch: &Fetch, sq: &Square, geo: &Geo) -> Result<Vec<PackBox>, String> {
    let b = Bounds::of(sq, geo);
    let area = format!("{:.4},{:.4},{:.4},{:.4}", b.lat0, b.lon0, b.lat1, b.lon1);
    let q = format!(
        "[out:json][timeout:90];way[\"building\"][\"height\"~\"^([3-9][0-9]|[1-4][0-9][0-9])([.][0-9]+)?( ?m)?$\"]({area});out tags geom;"
    );
    let bytes = fetch.get("buildings.json", |a| a.post(OVERPASS).send_form([("data", &q)]).map_err(Box::new))?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("buildings: {e}"))?;
    let mut out: Vec<PackBox> = v["elements"]
        .as_array()
        .ok_or("buildings: no elements")?
        .iter()
        // The towers of the bridges are landmarks.
        .filter(|el| el["tags"]["bridge:support"].is_null())
        .filter_map(|el| {
            let height: f32 = el["tags"]["height"].as_str()?.trim_end_matches('m').trim().parse().ok()?;
            let outline: Vec<(f32, f32)> = el["geometry"]
                .as_array()?
                .iter()
                .filter_map(|p| Some(geo.to_ne(p["lat"].as_f64()?, p["lon"].as_f64()?)))
                .map(|(n, e)| (n as f32, e as f32))
                .collect();
            Some(PackBox { height, ..smallest_box(&outline)? })
        })
        .collect();
    out.sort_by(|a, b| b.height.total_cmp(&a.height).then(a.north.total_cmp(&b.north)));
    Ok(out)
}

/// The smallest box round an outline (north, east): one of its sides lies along one of the
/// outline's.
fn smallest_box(outline: &[(f32, f32)]) -> Option<PackBox> {
    let mut best: Option<PackBox> = None;
    for side in outline.windows(2) {
        let (dn, de) = (side[1].0 - side[0].0, side[1].1 - side[0].1);
        if dn.hypot(de) < 1.0 {
            continue;
        }
        let (s, c) = de.atan2(dn).sin_cos();
        let span = |f: &dyn Fn(&(f32, f32)) -> f32| {
            outline.iter().map(f).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        let (a0, a1) = span(&|p| p.0 * c + p.1 * s);
        let (b0, b1) = span(&|p| p.1 * c - p.0 * s);
        let (a, b) = ((a0 + a1) * 0.5, (b0 + b1) * 0.5);
        let (along, across, turn) = if a1 - a0 >= b1 - b0 { (a1 - a0, b1 - b0, 0.0) } else { (b1 - b0, a1 - a0, 90.0) };
        if best.is_none_or(|x| along * across < x.length * x.width) {
            best = Some(PackBox {
                north: a * c - b * s,
                east: a * s + b * c,
                length: along,
                width: across,
                height: 0.0,
                heading: (de.atan2(dn).to_degrees() + turn).rem_euclid(180.0),
            });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_building_gets_the_box_it_fills() {
        // 40 m by 20 m about (100, 200), its long side 30 degrees from north.
        let (s, c) = 30f32.to_radians().sin_cos();
        let mut p: Vec<(f32, f32)> = [(20.0, 10.0), (20.0, -10.0), (-20.0, -10.0), (-20.0, 10.0)]
            .map(|(a, b): (f32, f32)| (100.0 + a * c - b * s, 200.0 + a * s + b * c))
            .into();
        p.push(p[0]);
        let b = smallest_box(&p).unwrap();
        assert!((b.north - 100.0).abs() < 0.01 && (b.east - 200.0).abs() < 0.01, "{b:?}");
        assert!((b.length - 40.0).abs() < 0.01 && (b.width - 20.0).abs() < 0.01, "{b:?}");
        assert!((b.heading - 30.0).abs() < 0.01, "{b:?}");
    }

    #[test]
    fn the_legend_of_the_land_cover() {
        assert_eq!(class([70, 107, 159]), cover::WATER);
        assert_eq!(class([172, 1, 1]), cover::HIGH);
        assert_eq!(class([28, 95, 44]), cover::FOREST);
    }
}

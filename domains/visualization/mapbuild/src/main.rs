//! Builds real-world map packs for sim001.
//!
//!   cargo run --release -p visualization_mapbuild -- cypress [berkeley ...] [--if-changed]
//!
//! Reads `maps/<name>/map.txt`, downloads USGS 3DEP lidar elevation, USGS NAIP imagery (colour
//! and near-infrared) and OpenStreetMap runways/buildings, and writes the pack in the
//! user's data folder (`visualization_mappack::folders`):
//! `height.f32`, `ortho_wide.jpg`, `ortho_core.jpg`, `landcover.png`, `trees.bin`,
//! `buildings.txt`, `docks.txt`, `boats.txt`, `rocks.txt`, `brush.txt`, `runway.txt`, the ground station's map in `console/`, and `pack.txt`. Trees are
//! grown where the photo shows canopy. The launcher runs it in the background for each place that is
//! missing or out of date. What it downloads is kept in the user's cache folder, so a run that stopped
//! goes on from there. With `--if-changed` it leaves a pack that is up to date as it is.

mod fetch;
mod footprint;
mod marina;
mod osm;
mod shore;
mod town;

use fetch::{Downloader, Mosaic, Progress, Request};
use image::{GrayImage, RgbImage};
use std::path::{Path, PathBuf};
use visualization_mappack::{
    self as mappack, MapConfig, PackBox, PackMeta, PackState, PackTree, Square, cover, folders,
};

/// Elevation grid spacing, wide photo and core photo resolutions (m/px), core size (m).
const HEIGHT_M: f32 = 2.0;
const WIDE_M: f32 = 1.0;
const CORE_M: f32 = 0.4;
/// Nothing grows this near the pilot box (m).
const HOME_CLEAR: f32 = 45.0;
const CORE_SIZE: f32 = 1600.0;
/// Keep the forest within what the sim can draw.
const MAX_TREES: usize = 60_000;

fn main() {
    let args = cli::args(&cli::doc(include_str!("main.rs")));
    let names: Vec<&String> = args.iter().skip(1).filter(|a| !a.starts_with("--")).collect();
    if names.is_empty() {
        eprintln!("usage: mapbuild <map name>... [--if-changed]   (directories in maps/ with a map.txt)");
        std::process::exit(2);
    }
    // In an app bundle the launcher says where the resources are (SIM001_HOME).
    let maps = std::env::var_os("SIM001_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.."))
        .join("maps");
    let mut failed = false;
    for name in names {
        if args.iter().any(|a| a == "--if-changed")
            && mappack::pack_state(&maps, name, &folders::pack_dir(name)) == PackState::Current
        {
            println!("{name}: up to date");
            continue;
        }
        if let Err(e) = build(&maps, name) {
            eprintln!("mapbuild: {name}: {e}");
            failed = true;
        }
    }
    if failed {
        eprintln!("What is downloaded is kept: start it again to go on from there.");
        std::process::exit(1);
    }
}

/// An empty folder beside the pack to write the new one in, without what a stopped run left there.
fn part_dir(pack: &Path) -> Result<PathBuf, String> {
    let parent = pack.parent().ok_or("the pack has no folder")?;
    let prefix = format!(".{}.", pack.file_name().unwrap_or_default().to_string_lossy());
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    for e in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        // Another mapbuild may be at work on a young one.
        if e.file_name().to_string_lossy().starts_with(&prefix) && old.is_some_and(|t| t.as_secs() > 3600) {
            std::fs::remove_dir_all(e.path()).ok();
        }
    }
    let part = parent.join(format!("{prefix}{}", std::process::id()));
    std::fs::remove_dir_all(&part).ok();
    std::fs::create_dir_all(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    Ok(part)
}

/// Puts the finished `part` in the place of `pack`.
fn swap_in(part: &Path, pack: &Path) -> Result<(), String> {
    let old = part.with_extension("old");
    std::fs::rename(pack, &old).ok();
    let done = std::fs::rename(part, pack).map_err(|e| format!("{}: {e}", pack.display()));
    if done.is_err() {
        std::fs::rename(&old, pack).ok();
    }
    std::fs::remove_dir_all(old).ok();
    done
}

fn build(maps: &Path, name: &str) -> Result<(), String> {
    let t0 = std::time::Instant::now();
    let cfg = MapConfig::load(maps, name)?;
    let mut source = mappack::source_stamp(maps, name).map_err(|e| e.to_string())?;
    let pack = folders::pack_dir(name);
    let geo = cfg.geo();
    println!(
        "{}: {:.0} m square around {:.5}, {:.5}; home {:.5}, {:.5}",
        cfg.title, cfg.size_m, cfg.center_lat, cfg.center_lon, cfg.home_lat, cfg.home_lon
    );

    let (cn, ce) = geo.to_ne(cfg.center_lat, cfg.center_lon);
    let sq = |size: f32, m: f32, n: f32, e: f32| Square {
        centre_n: n,
        centre_e: e,
        size_m: size,
        px: (size / m).round() as u32,
    };
    let height_sq = sq(cfg.size_m, HEIGHT_M, cn as f32, ce as f32);
    let wide_sq = sq(cfg.size_m, WIDE_M, cn as f32, ce as f32);
    let core_sq = sq(CORE_SIZE, CORE_M, 0.0, 0.0);

    // Lat/lon box covering a square (plus a margin for bilinear sampling).
    let bbox = |s: &Square, m: f32| {
        let half = s.size_m as f64 * 0.5 + 2.0 * m as f64;
        let (lat0, lon0) = geo.to_ll(s.centre_n as f64 - half, s.centre_e as f64 - half);
        let (lat1, lon1) = geo.to_ll(s.centre_n as f64 + half, s.centre_e as f64 + half);
        Request { lat0, lat1, lon0, lon1, m_per_px: m as f64 }
    };

    let (dem_box, wide_box, core_box) = (bbox(&height_sq, HEIGHT_M), bbox(&wide_sq, WIDE_M), bbox(&core_sq, CORE_M));
    // The wide photo twice (colour and near-infrared), and OpenStreetMap.
    let tiles = fetch::tiles(&dem_box, true) + 2 * fetch::tiles(&wide_box, false) + fetch::tiles(&core_box, false) + 2;
    let net = Downloader::new(folders::cache_dir(), Progress::new(tiles));
    let dem = net.dem(&dem_box)?;
    let wide_rgb = net.naip(&wide_box, false)?;
    let wide_nir = net.naip(&wide_box, true)?;
    let core_rgb = net.naip(&core_box, false)?;
    let (lat0, lon0) =
        geo.to_ll((wide_sq.centre_n - wide_sq.size_m * 0.5) as f64, (wide_sq.centre_e - wide_sq.size_m * 0.5) as f64);
    let (lat1, lon1) =
        geo.to_ll((wide_sq.centre_n + wide_sq.size_m * 0.5) as f64, (wide_sq.centre_e + wide_sq.size_m * 0.5) as f64);
    let osm = match net.osm(lat0, lon0, lat1, lon1) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("  OpenStreetMap unavailable ({e}); continuing without runway/buildings");
            source.push_str(mappack::INCOMPLETE);
            vec![]
        }
    };
    let more = net.osm_more(lat0, lon0, lat1, lon1).unwrap_or_else(|e| {
        eprintln!("  OpenStreetMap unavailable ({e}); continuing without the marinas and the buildings' parts");
        source.push_str(mappack::INCOMPLETE);
        vec![]
    });
    println!("  OpenStreetMap: {} features", osm.len() + more.len());

    net.progress.processing();
    let out = part_dir(&pack)?;
    // Elevation onto the metric grid.
    let heights = resample(&height_sq, |n, e| {
        let (lat, lon) = geo.to_ll(n as f64, e as f64);
        dem.sample(lat, lon, 0).unwrap_or(0.0)
    });
    let heights = despike(heights, height_sq.px as usize);
    let height_at = |n: f32, e: f32| sample_grid(&heights, &height_sq, n, e);
    let home_alt = height_at(0.0, 0.0);
    println!(
        "  home ground {:.1} m AMSL; terrain {:.0}..{:.0} m",
        home_alt,
        heights.iter().cloned().fold(f32::MAX, f32::min),
        heights.iter().cloned().fold(f32::MIN, f32::max)
    );
    let mut hb = Vec::with_capacity(heights.len() * 4);
    for h in &heights {
        hb.extend_from_slice(&h.to_le_bytes());
    }
    std::fs::write(out.join("height.f32"), hb).map_err(|e| e.to_string())?;

    // Photos onto their grids.
    let photo = |s: &Square, m: &Mosaic<u8>| -> RgbImage {
        let mut img = RgbImage::new(s.px, s.px);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let (n, e) = s.to_ne(x, y);
            let (lat, lon) = geo.to_ll(n as f64, e as f64);
            *p = image::Rgb([0, 1, 2].map(|b| m.sample(lat, lon, b).unwrap_or(0.0).round() as u8));
        }
        img
    };
    let wide = photo(&wide_sq, &wide_rgb);
    let core = photo(&core_sq, &core_rgb);
    let nir = resample_u8(&wide_sq, |n, e| {
        let (lat, lon) = geo.to_ll(n as f64, e as f64);
        wide_nir.sample(lat, lon, 0).unwrap_or(0.0)
    });
    save_jpeg(&wide, &out.join("ortho_wide.jpg"))?;
    save_jpeg(&core, &out.join("ortho_core.jpg"))?;

    // OSM features in pack coordinates.
    let mut features = osm::features(&osm, &geo, &cfg.osm_tags);
    features.extend(osm::features(&more, &geo, &cfg.osm_tags));
    let runways = runways(&features);
    // The terrain goes on a little past the photo, for a building on its edge.
    let edge = Square { size_m: wide_sq.size_m + 200.0, ..wide_sq };
    let buildings = town::buildings(&features, |p| edge.contains(p.0, p.1));
    if let Some(r) = runways.first() {
        println!(
            "  runway {:.0} x {:.0} m, heading {:03.0}, {:.0} m from home",
            r.length,
            r.width,
            r.heading,
            (r.north * r.north + r.east * r.east).sqrt()
        );
    }
    println!("  {} buildings, of {} boxes", buildings.last().map_or(0, |b| b.group + 1), buildings.len());
    mappack::write_boxes(&out.join("runway.txt"), &runways).map_err(|e| e.to_string())?;
    mappack::write_buildings(&out.join("buildings.txt"), &buildings).map_err(|e| e.to_string())?;
    let bright = |(n, e): (f32, f32)| {
        let (s, img) = if core_sq.contains(n, e) { (&core_sq, &core) } else { (&wide_sq, &wide) };
        let (x, y) = s.to_px(n, e);
        let at = |v: f32| (v.max(0.0) as u32).min(s.px - 1);
        img.get_pixel(at(x), at(y)).0.iter().map(|&c| c as f32).sum::<f32>() / 3.0
    };
    let water = |(n, e): (f32, f32)| height_at(n, e) < 1.0;
    let marina = marina::marina(&marina::Site { features: &features, bright: &bright, water: &water });
    println!("  {} stretches of dock, {} boats", marina.docks.len(), marina.boats.len());
    mappack::write_docks(&out.join("docks.txt"), &marina.docks).map_err(|e| e.to_string())?;
    mappack::write_boats(&out.join("boats.txt"), &marina.boats).map_err(|e| e.to_string())?;

    // MAPBUILD_PROBE="lat,lon;lat,lon": print vegetation statistics around points (for tuning
    // the classification to a region's imagery).
    if let Ok(probe) = std::env::var("MAPBUILD_PROBE") {
        for pt in probe.split(';') {
            let v: Vec<f64> = pt.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() != 2 {
                continue;
            }
            let (pn, pe) = geo.to_ne(v[0], v[1]);
            let (mut ndvi, mut bright, mut ratio) = (vec![], vec![], vec![]);
            for dy in -40..=40 {
                for dx in -40..=40 {
                    let (x, y) = wide_sq.to_px(pn as f32 + dy as f32, pe as f32 + dx as f32);
                    let (x, y) = (x as u32, y as u32);
                    if x >= wide_sq.px || y >= wide_sq.px {
                        continue;
                    }
                    let [r, g, b] = wide.get_pixel(x, y).0.map(|c| c as f32);
                    let ir = nir[(y * wide_sq.px + x) as usize] as f32;
                    ndvi.push((ir - r) / (ir + r + 1.0));
                    bright.push((r + g + b) / 3.0);
                    ratio.push(g / (r + 1.0));
                }
            }
            for a in [&mut ndvi, &mut bright, &mut ratio] {
                a.sort_by(f32::total_cmp);
            }
            let q = |a: &Vec<f32>, k: f32| a[((a.len() - 1) as f32 * k) as usize];
            println!(
                "  probe {pt}: ndvi p10 {:.2} p50 {:.2} p90 {:.2} | brightness p10 {:.0} p50 {:.0} p90 {:.0} | g/r p50 {:.2}",
                q(&ndvi, 0.1),
                q(&ndvi, 0.5),
                q(&ndvi, 0.9),
                q(&bright, 0.1),
                q(&bright, 0.5),
                q(&bright, 0.9),
                q(&ratio, 0.5)
            );
        }
    }

    // Land cover from colour + near-infrared + elevation.
    let mut lc = classify(&wide_sq, &wide, &nir, &height_at);
    for b in runways.iter() {
        paint_box(&mut lc, &wide_sq, b, cover::PAVED);
    }
    for b in buildings.iter() {
        paint_box(&mut lc, &wide_sq, &b.shape, cover::BUILDING);
    }
    let counts = (0..5u8)
        .map(|c| lc.as_raw().iter().filter(|&&v| v == c).count() as f32 / lc.as_raw().len() as f32 * 100.0)
        .collect::<Vec<_>>();
    println!(
        "  land cover: ground {:.0}%, trees {:.0}%, water {:.0}%, paved {:.0}%, buildings {:.1}%",
        counts[0], counts[1], counts[2], counts[3], counts[4]
    );
    lc.save(out.join("landcover.png")).map_err(|e| e.to_string())?;
    // A coloured copy for checking the classification against the photo.
    let palette = [[196, 178, 120], [24, 110, 34], [40, 90, 210], [150, 150, 150], [220, 40, 40]];
    RgbImage::from_fn(lc.width(), lc.height(), |x, y| image::Rgb(palette[lc.get_pixel(x, y).0[0].min(4) as usize]))
        .save(out.join("landcover_preview.png"))
        .map_err(|e| e.to_string())?;

    // The sea wall and the brush, off the docks' feet and the buildings.
    let cover_at = |p: (f32, f32)| {
        let (x, y) = wide_sq.to_px(p.0, p.1);
        let at = |v: f32| (v.max(0.0) as u32).min(wide_sq.px - 1);
        lc.get_pixel(at(x), at(y)).0[0]
    };
    let sea = |p: (f32, f32)| cover_at(p) == cover::WATER && height_at(p.0, p.1) < 1.5;
    let rocks = shore::rocks(
        &cfg.rocks,
        |p| height_at(p.0, p.1),
        sea,
        |p| cover_at(p) != cover::BUILDING && !marina.docks.iter().any(|d| marina::covers(&d.shape, p, 1.0)),
    );
    let open = |p: (f32, f32)| cover_at(p) == cover::GROUND && height_at(p.0, p.1) > 2.0 && p.0.hypot(p.1) > HOME_CLEAR;
    let brush = shore::brush(&cfg.brush, bright, open);
    println!("  {} boulders, {} bushes", rocks.len(), brush.len());
    mappack::write_spots(&out.join("rocks.txt"), &rocks).map_err(|e| e.to_string())?;
    mappack::write_spots(&out.join("brush.txt"), &brush).map_err(|e| e.to_string())?;

    let trees = grow_trees(&cfg, &wide_sq, &lc, &height_at, &runways);
    println!("  {} trees", trees.len());
    mappack::write_trees(&out.join("trees.bin"), &trees).map_err(|e| e.to_string())?;

    let meta = PackMeta {
        title: cfg.title.clone(),
        home_lat: cfg.home_lat,
        home_lon: cfg.home_lon,
        home_alt,
        launch_heading: cfg.launch_heading,
        height: height_sq,
        wide: wide_sq,
        core: core_sq,
        credits:
            "Elevation: USGS 3DEP. Imagery: USGS/USDA NAIP. Runway and buildings: (c) OpenStreetMap contributors, ODbL."
                .into(),
        source,
    };
    write_gcs_assets(&out.join(mappack::CONSOLE_DIR), &meta, &wide, &height_at, runways.first())?;
    meta.write(&out).map_err(|e| e.to_string())?;
    swap_in(&out, &pack)?;
    println!("done in {:.0} s: {}", t0.elapsed().as_secs_f32(), pack.display());
    Ok(())
}

fn resample(s: &Square, f: impl Fn(f32, f32) -> f32 + Sync) -> Vec<f32> {
    let n = s.px as usize;
    let mut v = vec![0.0f32; n * n];
    let threads = std::thread::available_parallelism().map(|t| t.get()).unwrap_or(4);
    let rows = n.div_ceil(threads);
    std::thread::scope(|sc| {
        for (k, chunk) in v.chunks_mut(rows * n).enumerate() {
            let f = &f;
            sc.spawn(move || {
                for (i, val) in chunk.iter_mut().enumerate() {
                    let (x, y) = ((i % n) as u32, (k * rows + i / n) as u32);
                    let (nn, e) = s.to_ne(x, y);
                    *val = f(nn, e);
                }
            });
        }
    });
    v
}

/// The elevation service has occasional garbage samples (spikes to thousands of metres and
/// deep pits, mostly over water). Replace anything far from its 5x5 neighbourhood median.
fn despike(mut g: Vec<f32>, n: usize) -> Vec<f32> {
    for _ in 0..2 {
        let src = g.clone();
        let mut fixed = 0;
        for y in 2..n - 2 {
            for x in 2..n - 2 {
                let mut w = [0.0f32; 25];
                let mut k = 0;
                for dy in 0..5 {
                    for dx in 0..5 {
                        w[k] = src[(y + dy - 2) * n + x + dx - 2];
                        k += 1;
                    }
                }
                w.sort_by(f32::total_cmp);
                let med = w[12];
                if (src[y * n + x] - med).abs() > 40.0 {
                    g[y * n + x] = med;
                    fixed += 1;
                }
            }
        }
        // The outermost two rows/columns: copy inward.
        for i in 0..n {
            for (a, b) in [(0, 2), (1, 2), (n - 1, n - 3), (n - 2, n - 3)] {
                g[a * n + i] = g[b * n + i];
                g[i * n + a] = g[i * n + b];
            }
        }
        if fixed == 0 {
            break;
        }
        println!("  despiked {fixed} elevation samples");
    }
    g
}

fn resample_u8(s: &Square, f: impl Fn(f32, f32) -> f32 + Sync) -> Vec<u8> {
    resample(s, f).into_iter().map(|v| v.round().clamp(0.0, 255.0) as u8).collect()
}

fn sample_grid(g: &[f32], s: &Square, n: f32, e: f32) -> f32 {
    let w = s.px as usize;
    let (x, y) = s.to_px(n, e);
    let (fx, fy) = ((x - 0.5).clamp(0.0, (w - 1) as f32 - 0.001), (y - 0.5).clamp(0.0, (w - 1) as f32 - 0.001));
    let (i, j) = (fx as usize, fy as usize);
    let (tx, ty) = (fx - i as f32, fy - j as f32);
    let at = |i: usize, j: usize| g[j * w + i];
    let top = at(i, j) + (at(i + 1, j) - at(i, j)) * tx;
    let bot = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * tx;
    top + (bot - top) * ty
}

fn save_jpeg(img: &RgbImage, path: &Path) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), 90);
    enc.encode_image(img).map_err(|e| format!("{}: {e}", path.display()))
}

/// Per pixel: water (dark in near-infrared, at sea level), trees (stronger vegetation signal and
/// darker than the image's typical land, with crown texture where the signal is weak), paved
/// (grey, no vegetation), else ground (grass, dirt, gravel). Thresholds adapt to each region's
/// imagery: NAIP from different states and years differs a lot in brightness and NIR.
fn classify(s: &Square, rgb: &RgbImage, nir: &[u8], height_at: &impl Fn(f32, f32) -> f32) -> GrayImage {
    let n = s.px;
    let at = |x: u32, y: u32| {
        let [r, g, b] = rgb.get_pixel(x, y).0.map(|v| v as f32);
        let ir = nir[(y * n + x) as usize] as f32;
        ((ir - r) / (ir + r + 1.0), (r + g + b) / 3.0, r, g, b, ir)
    };
    // Typical land (not sea): medians of NDVI and brightness.
    let (mut nd, mut br) = (vec![], vec![]);
    for y in (0..n).step_by(7) {
        for x in (0..n).step_by(7) {
            let (ndvi, bright, ..) = at(x, y);
            let (north, east) = s.to_ne(x, y);
            if height_at(north, east) > 1.0 {
                nd.push(ndvi);
                br.push(bright);
            }
        }
    }
    nd.sort_by(f32::total_cmp);
    br.sort_by(f32::total_cmp);
    let (land_ndvi, land_bright) =
        (nd.get(nd.len() / 2).copied().unwrap_or(0.3), br.get(br.len() / 2).copied().unwrap_or(80.0));
    let tree_ndvi = (land_ndvi + 0.12).min(0.2);
    let tree_bright = (land_bright * 0.85).max(95.0);
    println!(
        "  land: median NDVI {land_ndvi:.2}, brightness {land_bright:.0} -> trees: NDVI > {tree_ndvi:.2}, brightness < {tree_bright:.0}"
    );

    let mut lc = GrayImage::new(n, n);
    for (x, y, p) in lc.enumerate_pixels_mut() {
        let (ndvi, bright, r, g, b, ir) = at(x, y);
        let (north, east) = s.to_ne(x, y);
        let h = height_at(north, east);
        // Crown texture: brightness spread in a 5x5 window (canopies are lumpy, lawns smooth).
        let textured = || {
            let (x0, y0) = (x.saturating_sub(2), y.saturating_sub(2));
            let (x1, y1) = ((x + 2).min(n - 1), (y + 2).min(n - 1));
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for yy in y0..=y1 {
                for xx in x0..=x1 {
                    let v = at(xx, yy).1;
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            hi - lo > 28.0
        };
        // Sea: near sea level and not vegetated (catches sun glint too). Inland water: very dark
        // in near-infrared; small patches of that are shadows, removed below.
        p.0[0] = if (h < 0.8 && ndvi < 0.2) || (ndvi < -0.05 && ir < 45.0) {
            cover::WATER
        } else if ndvi > tree_ndvi && bright < tree_bright && g >= r * 0.85 && (ndvi > 0.35 || textured()) {
            cover::TREE
        } else if ndvi < 0.08 && (r - b).abs() < 0.10 * bright && bright > 60.0 {
            // Neutral grey: concrete, asphalt, gravel. (Dry grass is as unvegetated, but warm.)
            cover::PAVED
        } else {
            cover::GROUND
        };
    }
    drop_small_water(&mut lc, 5000);
    // Majority filter for trees: drops single-pixel speckle and fills canopy gaps.
    let src = lc.clone();
    for y in 1..n - 1 {
        for x in 1..n - 1 {
            let c = src.get_pixel(x, y).0[0];
            if c != cover::TREE && c != cover::GROUND {
                continue;
            }
            let mut trees = 0;
            for dy in 0..3 {
                for dx in 0..3 {
                    trees += (src.get_pixel(x + dx - 1, y + dy - 1).0[0] == cover::TREE) as u32;
                }
            }
            lc.put_pixel(
                x,
                y,
                image::Luma([if trees >= 5 {
                    cover::TREE
                } else if c == cover::TREE && trees < 3 {
                    cover::GROUND
                } else {
                    c
                }]),
            );
        }
    }
    lc
}

/// Water regions smaller than `min_px` are shadows (dark in near-infrared like water): they
/// become trees when mostly surrounded by canopy, else ground.
fn drop_small_water(lc: &mut GrayImage, min_px: usize) {
    let (w, h) = (lc.width() as usize, lc.height() as usize);
    let mut seen = vec![false; w * h];
    let mut stack = Vec::new();
    let mut region = Vec::new();
    let mut dropped = 0;
    for start in 0..w * h {
        if seen[start] || lc.as_raw()[start] != cover::WATER {
            continue;
        }
        region.clear();
        stack.push(start);
        seen[start] = true;
        let mut tree_edges = 0usize;
        let mut edges = 0usize;
        while let Some(i) = stack.pop() {
            region.push(i);
            let (x, y) = (i % w, i / w);
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                let c = lc.as_raw()[j];
                if c == cover::WATER {
                    if !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                } else {
                    edges += 1;
                    tree_edges += (c == cover::TREE) as usize;
                }
            }
        }
        if region.len() < min_px {
            let fill = if tree_edges * 2 > edges { cover::TREE } else { cover::GROUND };
            for &i in &region {
                lc.put_pixel((i % w) as u32, (i / w) as u32, image::Luma([fill]));
            }
            dropped += 1;
        }
    }
    println!("  dropped {dropped} small dark patches (shadows) from water");
}

fn hash(a: i32, b: i32, salt: u32) -> f32 {
    let mut h =
        (a as u32).wrapping_mul(374_761_393) ^ (b as u32).wrapping_mul(668_265_263) ^ salt.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00ff_ffff) as f32 / 0x00ff_ffff as f32
}

/// Jittered-grid trees inside the canopy mask: dense near home, sparser further out (the photo
/// carries the far forest), clear of the runway and the pilot box.
fn grow_trees(
    cfg: &MapConfig,
    s: &Square,
    lc: &GrayImage,
    height_at: &impl Fn(f32, f32) -> f32,
    runways: &[PackBox],
) -> Vec<PackTree> {
    let canopy = |n: f32, e: f32| -> bool {
        let (x, y) = s.to_px(n, e);
        if x < 1.0 || y < 1.0 || x >= s.px as f32 - 1.0 || y >= s.px as f32 - 1.0 {
            return false;
        }
        let mut k = 0;
        for (dx, dy) in [(0.0, 0.0), (1.5, 0.0), (-1.5, 0.0), (0.0, 1.5), (0.0, -1.5)] {
            let (xx, yy) =
                ((x + dx).clamp(0.0, s.px as f32 - 1.0) as u32, (y + dy).clamp(0.0, s.px as f32 - 1.0) as u32);
            k += (lc.get_pixel(xx, yy).0[0] == cover::TREE) as u32;
        }
        k >= 4
    };
    let on_runway = |n: f32, e: f32| {
        runways.iter().any(|r| {
            let (sn, cn) = r.heading.to_radians().sin_cos();
            let (dn, de) = (n - r.north, e - r.east);
            let along = dn * cn + de * sn;
            let across = -dn * sn + de * cn;
            along.abs() < r.length * 0.5 + 15.0 && across.abs() < r.width * 0.5 + 8.0
        })
    };
    let mut scale = 1.0f32;
    loop {
        let mut trees = Vec::new();
        for (spacing, r0, r1) in
            [(5.5 * scale, 0.0, 700.0), (9.0 * scale, 700.0, 1600.0), (16.0 * scale, 1600.0, f32::MAX)]
        {
            let half = s.size_m * 0.5;
            let (n0, n1, e0, e1) = (s.centre_n - half, s.centre_n + half, s.centre_e - half, s.centre_e + half);
            let (i0, i1) = ((e0 / spacing).floor() as i32, (e1 / spacing).ceil() as i32);
            let (j0, j1) = ((n0 / spacing).floor() as i32, (n1 / spacing).ceil() as i32);
            for j in j0..j1 {
                for i in i0..i1 {
                    let e = (i as f32 + 0.15 + 0.7 * hash(i, j, 1)) * spacing;
                    let n = (j as f32 + 0.15 + 0.7 * hash(i, j, 2)) * spacing;
                    let d = (n * n + e * e).sqrt();
                    if d < r0 || d >= r1 || d < 30.0 || !canopy(n, e) || on_runway(n, e) {
                        continue;
                    }
                    let t = hash(i, j, 3);
                    trees.push(PackTree {
                        north: n,
                        east: e,
                        height: cfg.tree_min_m + (cfg.tree_max_m - cfg.tree_min_m) * t.powf(0.8),
                        conifer: hash(i, j, 4) < cfg.conifer_fraction,
                        shade: (hash(i, j, 5) * 4.0) as u8,
                    });
                }
            }
        }
        let _ = height_at;
        if trees.len() <= MAX_TREES {
            return trees;
        }
        scale *= (trees.len() as f32 / MAX_TREES as f32).sqrt() * 1.02;
    }
}

/// The runways, as paved strips, the longest first.
fn runways(features: &[osm::Feature]) -> Vec<PackBox> {
    let mut runways: Vec<PackBox> = features
        .iter()
        .filter(|f| f.tag("aeroway") == Some("runway"))
        .map(|f| {
            // A closed one has its first point once.
            let pts = &f.lines[0];
            let mut b = oriented_box(pts);
            b.width = f.number("width").unwrap_or(if pts.len() <= 3 { 20.0 } else { b.width.max(8.0) });
            b
        })
        .collect();
    runways.sort_by(|a, b| b.length.total_cmp(&a.length));
    runways
}

/// Principal-axis box around points (north, east).
fn oriented_box(pts: &[(f32, f32)]) -> PackBox {
    let n = pts.len() as f32;
    let (mn, me) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 / n, a.1 + p.1 / n));
    let (mut snn, mut see, mut sne) = (0.0, 0.0, 0.0);
    for &(pn, pe) in pts {
        snn += (pn - mn) * (pn - mn);
        see += (pe - me) * (pe - me);
        sne += (pn - mn) * (pe - me);
    }
    // Long-axis direction (as a heading from north toward east).
    let ang = 0.5 * (2.0 * sne).atan2(snn - see);
    let (sa, ca) = ang.sin_cos();
    let (mut a0, mut a1, mut b0, mut b1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for &(pn, pe) in pts {
        let (dn, de) = (pn - mn, pe - me);
        let a = dn * ca + de * sa;
        let b = -dn * sa + de * ca;
        a0 = a0.min(a);
        a1 = a1.max(a);
        b0 = b0.min(b);
        b1 = b1.max(b);
    }
    let (ac, bc) = ((a0 + a1) * 0.5, (b0 + b1) * 0.5);
    PackBox {
        north: mn + ac * ca - bc * sa,
        east: me + ac * sa + bc * ca,
        length: a1 - a0,
        width: b1 - b0,
        height: 0.0,
        heading: ang.to_degrees().rem_euclid(360.0),
    }
}

fn paint_box(lc: &mut GrayImage, s: &Square, b: &PackBox, class: u8) {
    let (sn, cn) = b.heading.to_radians().sin_cos();
    let r = 0.5 * (b.length * b.length + b.width * b.width).sqrt();
    let (x0, y0) = s.to_px(b.north + r, b.east - r);
    let (x1, y1) = s.to_px(b.north - r, b.east + r);
    for y in (y0.max(0.0) as u32)..(y1.min(s.px as f32) as u32) {
        for x in (x0.max(0.0) as u32)..(x1.min(s.px as f32) as u32) {
            let (n, e) = s.to_ne(x, y);
            let (dn, de) = (n - b.north, e - b.east);
            if (dn * cn + de * sn).abs() <= b.length * 0.5 && (-dn * sn + de * cn).abs() <= b.width * 0.5 {
                lc.put_pixel(x, y, image::Luma([class]));
            }
        }
    }
}

/// The ground station's map: the photo itself (it's a real place), a height grid relative to
/// home, and the georeference, in the same format `sim001 --export-map` writes.
fn write_gcs_assets(
    dir: &Path,
    meta: &PackMeta,
    wide: &RgbImage,
    height_at: &impl Fn(f32, f32) -> f32,
    runway: Option<&PackBox>,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let px = 2560.min(wide.width());
    image::imageops::resize(wide, px, px, image::imageops::FilterType::Triangle)
        .save(dir.join("terrain_map.png"))
        .map_err(|e| e.to_string())?;
    let n = 321;
    let s = &meta.wide;
    let mut hb = Vec::with_capacity(n * n * 4);
    let step = s.size_m / (n - 1) as f32;
    for j in 0..n {
        for i in 0..n {
            let north = s.centre_n + s.size_m * 0.5 - j as f32 * step;
            let east = s.centre_e - s.size_m * 0.5 + i as f32 * step;
            hb.extend_from_slice(&(height_at(north, east) - meta.home_alt).to_le_bytes());
        }
    }
    std::fs::write(dir.join("terrain_height.bin"), hb).map_err(|e| e.to_string())?;
    let mut txt = format!(
        "# Built by domains/visualization/mapbuild from {}\nsize_m={}\nmap_px={px}\ncentre_north={}\ncentre_east={}\nheight_n={n}\n\
home_lat={}\nhome_lon={}\nhome_alt={}\n",
        meta.title, s.size_m, s.centre_n, s.centre_e, meta.home_lat, meta.home_lon, meta.home_alt
    );
    if let Some(r) = runway {
        txt.push_str(&format!(
            "runway_north={}\nrunway_east={}\nrunway_length={}\nrunway_width={}\nrunway_heading={}\n",
            r.north, r.east, r.length, r.width, r.heading
        ));
    }
    std::fs::write(dir.join("terrain_map.txt"), txt).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_pack_takes_the_place_of_the_old_one_and_leaves_nothing_behind() {
        let root = std::env::temp_dir().join(format!("sim001_mapbuild_{}", std::process::id()));
        let pack = root.join("maps/field");
        for text in ["first", "second"] {
            let part = part_dir(&pack).unwrap();
            std::fs::write(part.join("pack.txt"), text).unwrap();
            swap_in(&part, &pack).unwrap();
            assert_eq!(std::fs::read_to_string(pack.join("pack.txt")).unwrap(), text);
            assert_eq!(std::fs::read_dir(root.join("maps")).unwrap().count(), 1);
        }
        std::fs::remove_dir_all(root).ok();
    }
}

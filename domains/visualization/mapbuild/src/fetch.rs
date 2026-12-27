//! Downloads: USGS ArcGIS ImageServer rasters (3DEP elevation, NAIP imagery) and OpenStreetMap
//! features via Overpass. Everything is public, and often slow: the image servers' gateway gives up
//! (504) on a picture that takes more than 40 s to draw. So a tile that is too much for the server
//! comes in smaller parts, anything else that fails is asked for again after a wait, and every
//! answer is kept, so that a run goes on from where the last one stopped.

use std::io::Read;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

const UA: &str = "sim001-mapbuild/0.1 (flight simulator map builder)";
const DEM_SERVICE: &str =
    "https://elevation.nationalmap.gov/arcgis/rest/services/3DEPElevation/ImageServer/exportImage";
const NAIP_SERVICE: &str =
    "https://imagery.nationalmap.gov/arcgis/rest/services/USGSNAIPImagery/ImageServer/exportImage";
const OVERPASS: [&str; 3] = [
    "https://overpass.kumi.systems/api/interpreter",
    "https://overpass-api.de/api/interpreter",
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
];

/// The widest tile asked for. The elevation service advertises 8000 px but fails above ~2000.
/// (These decide the requests, so a change makes the caches there are useless.)
const DEM_PX: usize = 1500;
const NAIP_PX: usize = 2500;
/// How many times a request is made before the build gives up, and the longest wait between two.
const TRIES: u32 = 6;
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// A tile is cut in four at most this many times, into parts no smaller than this.
const CUTS: u32 = 2;
const SMALLEST_PX: usize = 256;
/// The share of the whole build that is downloads (the rest is a few seconds of work).
const DOWNLOADS: f64 = 95.0;

/// Why a request failed.
enum Failure {
    /// It took the server too long: less of it may work.
    Slow(String),
    /// Something that may pass.
    Passing(String),
    /// The server will not do it, however often it is asked.
    Refused(String),
}

impl Failure {
    fn why(self) -> String {
        match self {
            Failure::Slow(e) | Failure::Passing(e) | Failure::Refused(e) => e,
        }
    }
}

/// How far the build is. Each line is `[ 42%] what it does now`: the launcher's progress bar reads
/// it (domains/teleoperation/launcher/src/job.rs).
pub struct Progress {
    total: f64,
    done: Mutex<f64>,
}

impl Progress {
    /// `total` tiles to fetch.
    pub fn new(total: usize) -> Progress {
        Progress { total: total.max(1) as f64, done: Mutex::new(0.0) }
    }

    fn percent(&self) -> f64 {
        *self.done.lock().unwrap() / self.total * DOWNLOADS
    }

    fn add(&self, tiles: f64) {
        *self.done.lock().unwrap() += tiles;
    }

    fn say(&self, what: &str) {
        println!("[{:3.0}%] {what}", self.percent().floor());
    }

    /// The downloads are over.
    pub fn processing(&self) {
        println!("[{DOWNLOADS:3.0}%] making the map");
    }
}

pub struct Downloader {
    /// Every answer is kept here, by request.
    cache: PathBuf,
    dem: String,
    naip: String,
    overpass: Vec<String>,
    agent: ureq::Agent,
    /// The first wait before a request is made again; each one after it is twice as long.
    wait: Duration,
    pub progress: Progress,
}

/// A part of a layer, in its pixels.
#[derive(Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Rect {
    fn quarters(self) -> [Rect; 4] {
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        [(0, 0), (w, 0), (0, h), (w, h)].map(|(x, y)| Rect {
            x: self.x + x,
            y: self.y + y,
            w: if x == 0 { w } else { self.w - w },
            h: if y == 0 { h } else { self.h - h },
        })
    }
}

/// Whether a tile that was cut `cuts` times can be cut again.
fn can_cut(rect: Rect, cuts: u32) -> bool {
    cuts < CUTS && rect.w.min(rect.h) >= 2 * SMALLEST_PX
}

/// Copies the pixels of `part` into those of `whole`.
fn paste<T: Copy>(whole: Rect, data: &mut [T], part: Rect, px: &[T], bands: usize) {
    for row in 0..part.h {
        let at = ((part.y - whole.y + row) * whole.w + part.x - whole.x) * bands;
        data[at..at + part.w * bands].copy_from_slice(&px[row * part.w * bands..(row + 1) * part.w * bands]);
    }
}

/// A picture to fetch: which request gives a part of it, and how to read the answer (pixels
/// row-major, `bands` per pixel).
struct Layer<U, D> {
    what: &'static str,
    max_px: usize,
    bands: usize,
    url: U,
    decode: D,
}

/// A lat/lon-aligned raster mosaic: pixel (x, y) covers lon0 + x*dlon, lat1 - y*dlat.
pub struct Mosaic<T> {
    pub w: usize,
    pub h: usize,
    pub bands: usize,
    pub lon0: f64,
    pub lat1: f64,
    pub dlon: f64,
    pub dlat: f64,
    pub data: Vec<T>,
}

impl<T: Copy + Default + Into<f32>> Mosaic<T> {
    /// Bilinear sample of `band` at a lat/lon; None outside.
    pub fn sample(&self, lat: f64, lon: f64, band: usize) -> Option<f32> {
        let fx = (lon - self.lon0) / self.dlon - 0.5;
        let fy = (self.lat1 - lat) / self.dlat - 0.5;
        if fx < 0.0 || fy < 0.0 || fx >= (self.w - 1) as f64 || fy >= (self.h - 1) as f64 {
            return None;
        }
        let (x, y) = (fx as usize, fy as usize);
        let (tx, ty) = ((fx - x as f64) as f32, (fy - y as f64) as f32);
        let at = |x: usize, y: usize| -> f32 { self.data[(y * self.w + x) * self.bands + band].into() };
        let top = at(x, y) + (at(x + 1, y) - at(x, y)) * tx;
        let bot = at(x, y + 1) + (at(x + 1, y + 1) - at(x, y + 1)) * tx;
        Some(top + (bot - top) * ty)
    }
}

/// Lat/lon box and the pixel size (degrees) to fetch it at.
pub struct Request {
    pub lat0: f64,
    pub lat1: f64,
    pub lon0: f64,
    pub lon1: f64,
    pub m_per_px: f64,
}

impl Request {
    /// How many tiles no bigger than `max_px` it takes, across and down.
    fn tiles(&self, max_px: usize) -> (usize, usize) {
        let (_, _, w, h) = self.dims();
        (w.div_ceil(max_px), h.div_ceil(max_px))
    }

    fn dims(&self) -> (f64, f64, usize, usize) {
        // Square pixels in degrees: ArcGIS silently stretches the requested box to make the
        // output's pixels square in its spatial reference, which would misplace every tile.
        // (Across, a degree is shorter, so x gets finer than `m_per_px`; that's fine.)
        let dlat = self.m_per_px / 111_320.0;
        let dlon = dlat;
        let w = ((self.lon1 - self.lon0) / dlon).ceil() as usize;
        let h = ((self.lat1 - self.lat0) / dlat).ceil() as usize;
        (dlat, dlon, w, h)
    }
}

impl Downloader {
    pub fn new(cache: PathBuf, progress: Progress) -> Downloader {
        std::fs::create_dir_all(&cache).ok();
        Downloader {
            cache,
            dem: DEM_SERVICE.into(),
            naip: NAIP_SERVICE.into(),
            overpass: OVERPASS.map(String::from).into(),
            agent: agent(Duration::from_secs(120)),
            wait: Duration::from_secs(3),
            progress,
        }
    }

    fn file(&self, key: &str) -> PathBuf {
        // FNV-1a.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in key.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        self.cache.join(format!("{h:016x}"))
    }

    /// The answer kept for `key`, if there is one and `read` can read it.
    fn kept<T>(&self, key: &str, read: impl Fn(&[u8]) -> Result<T, String>) -> Option<T> {
        read(&std::fs::read(self.file(key)).ok()?).ok()
    }

    /// Keeps an answer: all of it or none, if the build is stopped now.
    fn keep(&self, key: &str, answer: &[u8]) {
        let file = self.file(key);
        let part = file.with_extension(format!("part{}", std::process::id()));
        if std::fs::write(&part, answer).and_then(|()| std::fs::rename(&part, &file)).is_err() {
            std::fs::remove_file(&part).ok();
        }
    }

    /// One tile of a layer, or a part of one that was cut `cuts` times; `share` of a tile of progress.
    fn tile<T, U, D>(
        &self,
        layer: &Layer<U, D>,
        rect: Rect,
        name: &str,
        cuts: u32,
        share: f64,
    ) -> Result<Vec<T>, String>
    where
        T: Copy + Default + Send,
        U: Fn(Rect) -> String + Sync,
        D: Fn(&[u8], usize, usize) -> Result<Vec<T>, String> + Sync,
    {
        let url = (layer.url)(rect);
        let read = |b: &[u8]| (layer.decode)(b, rect.w, rect.h);
        if let Some(px) = self.kept(&url, read) {
            self.progress.add(share);
            return Ok(px);
        }
        let can_cut = can_cut(rect, cuts);
        // An earlier run found it too much for the server, and got some of its parts.
        if self.has_parts(&layer.url, rect, cuts) {
            return self.in_parts(layer, rect, name, cuts, share);
        }
        if cuts == 0 {
            self.progress.say(name);
        }
        let got = self.ask(name, can_cut, |_| {
            let b = answer(self.agent.get(&url).call())?;
            // A server that is in trouble also sends a page or half a picture, and calls it fine.
            let px = read(&b).map_err(Failure::Passing)?;
            self.keep(&url, &b);
            Ok(px)
        });
        match got {
            Ok(px) => {
                self.progress.add(share);
                self.progress.say(&format!("{name}: done"));
                Ok(px)
            }
            Err(Failure::Slow(e)) if can_cut => {
                self.progress.say(&format!("{name}: too much for the server now ({e}), so in 4 smaller parts"));
                self.in_parts(layer, rect, name, cuts, share)
            }
            Err(e) => Err(e.why()),
        }
    }

    /// Whether some part of a tile is kept, however small.
    fn has_parts(&self, url: &impl Fn(Rect) -> String, rect: Rect, cuts: u32) -> bool {
        can_cut(rect, cuts)
            && rect.quarters().iter().any(|q| self.file(&url(*q)).exists() || self.has_parts(url, *q, cuts + 1))
    }

    /// A tile as its four quarters: at the same time, but those of a quarter one by one, so that the
    /// server never has more than four requests.
    fn in_parts<T, U, D>(
        &self,
        layer: &Layer<U, D>,
        rect: Rect,
        name: &str,
        cuts: u32,
        share: f64,
    ) -> Result<Vec<T>, String>
    where
        T: Copy + Default + Send,
        U: Fn(Rect) -> String + Sync,
        D: Fn(&[u8], usize, usize) -> Result<Vec<T>, String> + Sync,
    {
        let quarters = rect.quarters();
        let fetch =
            |i: usize| self.tile(layer, quarters[i], &format!("{name}, part {} of 4", i + 1), cuts + 1, share / 4.0);
        let parts: Vec<Result<Vec<T>, String>> = if cuts == 0 {
            std::thread::scope(|s| {
                let running = [0, 1, 2, 3].map(|i| s.spawn(move || fetch(i)));
                running.into_iter().map(|t| t.join().expect("a download")).collect()
            })
        } else {
            (0..4).map(fetch).collect()
        };
        let mut data = vec![T::default(); rect.w * rect.h * layer.bands];
        for (q, px) in quarters.into_iter().zip(parts) {
            paste(rect, &mut data, q, &px?, layer.bands);
        }
        Ok(data)
    }

    /// Makes a request (`request`, given the number of the try) until it works, with a longer wait
    /// each time. One that is `Slow` comes back at once if there is something better to do.
    fn ask<T>(
        &self,
        name: &str,
        slow_is_final: bool,
        request: impl Fn(u32) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let mut wait = self.wait;
        for n in 1.. {
            match request(n - 1) {
                Ok(got) => return Ok(got),
                Err(Failure::Slow(e)) if slow_is_final => return Err(Failure::Slow(e)),
                Err(Failure::Refused(e)) => return Err(Failure::Refused(format!("{name}: {e}"))),
                Err(e) if n == TRIES => {
                    return Err(Failure::Passing(format!("{name}: {} ({TRIES} tries)", e.why())));
                }
                Err(e) => {
                    self.progress.say(&format!(
                        "{name}: {}. Try {} of {TRIES} in {} s",
                        e.why(),
                        n + 1,
                        wait.as_secs()
                    ));
                    std::thread::sleep(wait);
                    wait = (wait * 2).min(LONGEST_WAIT);
                }
            }
        }
        unreachable!("the last try returns")
    }

    /// Fetches `req` as a grid of tiles, and stitches them.
    fn layer<T, U, D>(&self, req: &Request, layer: &Layer<U, D>) -> Result<Mosaic<T>, String>
    where
        T: Copy + Default + Send,
        U: Fn(Rect) -> String + Sync,
        D: Fn(&[u8], usize, usize) -> Result<Vec<T>, String> + Sync,
    {
        let (dlat, dlon, w, h) = req.dims();
        let (tx, ty) = req.tiles(layer.max_px);
        let (tw, th) = (w.div_ceil(tx), h.div_ceil(ty));
        let whole = Rect { x: 0, y: 0, w, h };
        let mut data = vec![T::default(); w * h * layer.bands];
        for j in 0..ty {
            for i in 0..tx {
                let (x, y) = (i * tw, j * th);
                let rect = Rect { x, y, w: tw.min(w - x), h: th.min(h - y) };
                let name = format!("{}: tile {} of {}", layer.what, j * tx + i + 1, tx * ty);
                paste(whole, &mut data, rect, &self.tile(layer, rect, &name, 0, 1.0)?, layer.bands);
            }
        }
        println!("  {}: {w}x{h} px, {:.2} m/px", layer.what, req.m_per_px);
        Ok(Mosaic { w, h, bands: layer.bands, lon0: req.lon0, lat1: req.lat1, dlon, dlat, data })
    }

    /// USGS 3DEP bare-earth elevation (best available: 1 m lidar where flown), metres AMSL.
    /// Water and no-data come back as sea level.
    pub fn dem(&self, req: &Request) -> Result<Mosaic<f32>, String> {
        let extra = "&format=tiff&pixelType=F32&noDataInterpretation=esriNoDataMatchAny&compression=None";
        self.layer(
            req,
            &Layer {
                what: "elevation",
                max_px: DEM_PX,
                bands: 1,
                url: |r| arcgis_url(&self.dem, extra, req, r),
                decode: decode_dem,
            },
        )
    }

    /// USGS NAIP orthoimagery: natural colour (3 bands) or near-infrared (1 band).
    pub fn naip(&self, req: &Request, nir: bool) -> Result<Mosaic<u8>, String> {
        let extra = format!("&format=jpg&compressionQuality=92&bandIds={}", if nir { "3" } else { "0,1,2" });
        self.layer(
            req,
            &Layer {
                what: match (nir, req.m_per_px < 1.0) {
                    (true, _) => "near-infrared photo",
                    (false, false) => "aerial photo",
                    (false, true) => "aerial photo around home",
                },
                max_px: NAIP_PX,
                bands: if nir { 1 } else { 3 },
                url: |r| arcgis_url(&self.naip, &extra, req, r),
                decode: |bytes: &[u8], w, h| {
                    let img = image::load_from_memory(bytes).map_err(|e| format!("not a picture ({e})"))?;
                    if (img.width() as usize, img.height() as usize) != (w, h) {
                        return Err(format!("the picture is {}x{}, not {w}x{h}", img.width(), img.height()));
                    }
                    Ok(if nir { img.into_luma8().into_raw() } else { img.into_rgb8().into_raw() })
                },
            },
        )
    }

    /// OSM runways and buildings in a lat/lon box, as Overpass JSON elements.
    pub fn osm(&self, lat0: f64, lon0: f64, lat1: f64, lon1: f64) -> Result<Vec<serde_json::Value>, String> {
        self.overpass(
            "runway and buildings",
            &format!(
                "[out:json][timeout:90];(way[\"aeroway\"=\"runway\"]({lat0},{lon0},{lat1},{lon1});\
way[\"building\"]({lat0},{lon0},{lat1},{lon1}););out tags geom;"
            ),
        )
    }

    /// What says more about the buildings (their parts, those with courtyards, what the land is used
    /// for), and the marinas and their piers. Parts are asked for a little way out, for a building on
    /// the edge. A query of its own, so that the kept answer to the other one is still good.
    pub fn osm_more(&self, lat0: f64, lon0: f64, lat1: f64, lon1: f64) -> Result<Vec<serde_json::Value>, String> {
        let bb = format!("({lat0:.6},{lon0:.6},{lat1:.6},{lon1:.6})");
        let wide = format!("({:.6},{:.6},{:.6},{:.6})", lat0 - 0.002, lon0 - 0.0025, lat1 + 0.002, lon1 + 0.0025);
        self.overpass(
            "building parts and marinas",
            &format!(
                "[out:json][timeout:90];(relation[\"building\"]{bb};way[\"building:part\"]{wide};\
way[\"man_made\"=\"pier\"]{bb};way[\"leisure\"=\"marina\"]{bb};\
way[\"landuse\"~\"^(residential|retail|commercial|industrial)$\"]{bb};);out body geom;"
            ),
        )
    }

    fn overpass(&self, name: &str, q: &str) -> Result<Vec<serde_json::Value>, String> {
        let read = |b: &[u8]| -> Result<Vec<serde_json::Value>, String> {
            let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("not JSON ({e})"))?;
            // Overpass says so here when it ran out of time, with only some of the features.
            match v["remark"].as_str() {
                Some(r) if r.contains("error") => Err(r.to_string()),
                _ => Ok(v["elements"].as_array().cloned().unwrap_or_default()),
            }
        };
        let got = match self.kept(q, read) {
            Some(v) => Ok(v),
            None => {
                self.progress.say(name);
                self.ask(name, false, |n| {
                    // Another server each time, so one that refuses is not the end.
                    let server = &self.overpass[n as usize % self.overpass.len()];
                    let b = answer(self.agent.post(server).send_form([("data", q)]))
                        .map_err(|e| Failure::Passing(e.why()))?;
                    let v = read(&b).map_err(Failure::Passing)?;
                    self.keep(q, &b);
                    Ok(v)
                })
                .map_err(Failure::why)
            }
        };
        self.progress.add(1.0);
        got
    }
}

/// How many tiles the elevation (`dem`) or a photo takes: what [`Progress`] counts.
pub fn tiles(req: &Request, dem: bool) -> usize {
    let (x, y) = req.tiles(if dem { DEM_PX } else { NAIP_PX });
    x * y
}

/// `limit` is for a whole request, with its answer.
fn agent(limit: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(limit))
        .user_agent(UA)
        .build()
        .into()
}

/// The body of an answer, or what went wrong.
fn answer(got: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Vec<u8>, Failure> {
    let body = got.and_then(|resp| {
        let mut b = Vec::new();
        resp.into_body().into_reader().read_to_end(&mut b)?;
        Ok(b)
    });
    match body {
        // ArcGIS reports errors as JSON with a 200.
        Ok(b) if b.starts_with(b"{\"error\"") => {
            Err(Failure::Passing(String::from_utf8_lossy(&b[..b.len().min(200)]).into_owned()))
        }
        Ok(b) => Ok(b),
        Err(ureq::Error::StatusCode(code @ (408 | 504))) => Err(Failure::Slow(format!("server time-out, {code}"))),
        Err(ureq::Error::StatusCode(code @ (429 | 500..))) => Err(Failure::Passing(format!("server error {code}"))),
        Err(ureq::Error::StatusCode(code)) => Err(Failure::Refused(format!("the server refused it ({code})"))),
        Err(ureq::Error::Timeout(_)) => Err(Failure::Slow("no answer in time".into())),
        Err(ureq::Error::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut => {
            Err(Failure::Slow("no answer in time".into()))
        }
        Err(e) => Err(Failure::Passing(e.to_string())),
    }
}

fn arcgis_url(service: &str, extra: &str, req: &Request, r: Rect) -> String {
    let (dlat, dlon, ..) = req.dims();
    let (lon0, lat1) = (req.lon0 + r.x as f64 * dlon, req.lat1 - r.y as f64 * dlat);
    let (lon1, lat0) = (lon0 + r.w as f64 * dlon, lat1 - r.h as f64 * dlat);
    format!(
        "{service}?bbox={lon0:.8},{lat0:.8},{lon1:.8},{lat1:.8}&bboxSR=4326&imageSR=4326&size={},{}\
&interpolation=RSP_BilinearInterpolation&f=image{extra}",
        r.w, r.h
    )
}

fn decode_dem(bytes: &[u8], w: usize, h: usize) -> Result<Vec<f32>, String> {
    let mut dec = tiff::decoder::Decoder::new(std::io::Cursor::new(bytes)).map_err(|e| format!("not a TIFF ({e})"))?;
    let (iw, ih) = dec.dimensions().map_err(|e| e.to_string())?;
    let img = dec.read_image().map_err(|e| e.to_string())?;
    let tiff::decoder::DecodingResult::F32(v) = img else { return Err("elevation isn't float32".into()) };
    if (iw as usize, ih as usize) != (w, h) {
        return Err(format!("the elevation is {iw}x{ih}, not {w}x{h}"));
    }
    Ok(v.into_iter().map(|z| if z.is_finite() && z > -500.0 && z < 9000.0 { z } else { 0.0 }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// What the fake server answers to the `n`th request, for a picture `w` px wide: a status, or
    /// one of these two.
    type Script = fn(n: usize, w: usize) -> u16;
    /// Nothing, for longer than the test waits.
    const SILENCE: u16 = 0;
    /// The start of an answer, and then nothing.
    const HALF: u16 = 1;

    /// An elevation server on this computer: the height of a pixel follows from where it is.
    fn server(script: Script) -> (String, Arc<AtomicUsize>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/dem", listener.local_addr().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut stream, count) = (stream.unwrap(), count.clone());
                std::thread::spawn(move || {
                    let mut line = String::new();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    reader.read_line(&mut line).unwrap();
                    let mut other = String::new();
                    while reader.read_line(&mut other).unwrap() > 2 {
                        other.clear();
                    }
                    let list = |key: &str| -> Vec<f64> {
                        let from = &line[line.find(key).unwrap() + key.len()..];
                        from[..from.find(['&', ' ']).unwrap()].split(',').map(|v| v.parse().unwrap()).collect()
                    };
                    let (bbox, size) = (list("bbox="), list("size="));
                    let (w, h) = (size[0] as usize, size[1] as usize);
                    let status = script(count.fetch_add(1, Ordering::SeqCst), w);
                    if status == SILENCE || status == HALF {
                        if status == HALF {
                            let _ = stream.write_all(b"HTTP/1.1 200 X\r\nContent-Length: 1000\r\n\r\nhalf");
                        }
                        std::thread::sleep(Duration::from_secs(30));
                        return;
                    }
                    let mut body = std::io::Cursor::new(vec![]);
                    if status == 200 {
                        let px: Vec<f32> = (0..w * h)
                            .map(|i| {
                                let lon = bbox[0] + ((i % w) as f64 + 0.5) / w as f64 * (bbox[2] - bbox[0]);
                                let lat = bbox[3] - ((i / w) as f64 + 0.5) / h as f64 * (bbox[3] - bbox[1]);
                                height(lat, lon)
                            })
                            .collect();
                        tiff::encoder::TiffEncoder::new(&mut body)
                            .unwrap()
                            .write_image::<tiff::encoder::colortype::Gray32Float>(w as u32, h as u32, &px)
                            .unwrap();
                    }
                    let body = body.into_inner();
                    let head =
                        format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
                });
            }
        });
        (address, asked)
    }

    fn height(lat: f64, lon: f64) -> f32 {
        ((lat - 40.0) * 20_000.0 + (lon + 100.0) * 7_000.0) as f32
    }

    /// 1100 x 1100 px: one tile.
    fn request() -> Request {
        let side = 1099.5 * 2.0 / 111_320.0;
        Request { lat0: 40.0, lat1: 40.0 + side, lon0: -100.0, lon1: -100.0 + side, m_per_px: 2.0 }
    }

    fn downloader(test: &str, address: &str) -> Downloader {
        let cache = std::env::temp_dir().join(format!("sim001_fetch_{test}_{}", std::process::id()));
        std::fs::remove_dir_all(&cache).ok();
        let mut d = Downloader::new(cache, Progress::new(1));
        d.dem = address.into();
        d.wait = Duration::from_millis(1);
        d
    }

    fn is_right(m: &Mosaic<f32>) {
        assert_eq!((m.w, m.h), (1100, 1100));
        for i in (0..m.w * m.h).step_by(997) {
            let (lat, lon) = (m.lat1 - ((i / m.w) as f64 + 0.5) * m.dlat, m.lon0 + ((i % m.w) as f64 + 0.5) * m.dlon);
            assert!((m.data[i] - height(lat, lon)).abs() < 0.05, "pixel {i}: {} not {}", m.data[i], height(lat, lon));
        }
    }

    #[test]
    fn a_tile_that_is_too_much_for_the_server_comes_in_parts() {
        let (address, asked) = server(|_, w| if w > 300 { 504 } else { 200 });
        let d = downloader("parts", &address);
        is_right(&d.dem(&request()).unwrap());
        assert_eq!(asked.load(Ordering::SeqCst), 1 + 4 + 16, "each size is tried once");
        assert!((d.progress.percent() - DOWNLOADS).abs() < 1e-6, "{}", d.progress.percent());
        // The next run has all of it, and does not ask for the big one again.
        is_right(&d.dem(&request()).unwrap());
        assert_eq!(asked.load(Ordering::SeqCst), 21);
        std::fs::remove_dir_all(&d.cache).ok();
    }

    #[test]
    fn a_server_in_trouble_is_asked_again() {
        let (address, asked) = server(|n, _| if n < 5 { 503 } else { 200 });
        let d = downloader("again", &address);
        is_right(&d.dem(&request()).unwrap());
        assert_eq!(asked.load(Ordering::SeqCst), 6);
        std::fs::remove_dir_all(&d.cache).ok();
    }

    #[test]
    fn the_build_gives_up_after_six_tries_and_goes_on_from_there_the_next_time() {
        // The whole tile and one part of it work, then nothing does.
        let (address, asked) = server(|n, w| {
            if w > 600 {
                504
            } else if !(3..=30).contains(&n) {
                200
            } else {
                500
            }
        });
        let d = downloader("up", &address);
        let e = d.dem(&request()).err().expect("the server never answers");
        assert!(e.contains("server error 500") && e.contains("6 tries"), "{e}");
        let kept = std::fs::read_dir(&d.cache).unwrap().count();
        assert_eq!(kept, 2, "the parts that came are kept");
        asked.store(100, Ordering::SeqCst);
        is_right(&d.dem(&request()).unwrap());
        assert_eq!(asked.load(Ordering::SeqCst), 102, "only the two that are missing");
        std::fs::remove_dir_all(&d.cache).ok();
    }

    #[test]
    fn a_request_that_the_server_refuses_is_not_repeated() {
        let (address, asked) = server(|_, _| 404);
        let d = downloader("refused", &address);
        assert!(d.dem(&request()).err().unwrap().contains("404"));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        std::fs::remove_dir_all(&d.cache).ok();
    }

    #[test]
    fn a_spoiled_file_in_the_cache_is_fetched_again() {
        let (address, asked) = server(|_, _| 200);
        let d = downloader("spoiled", &address);
        is_right(&d.dem(&request()).unwrap());
        let file = std::fs::read_dir(&d.cache).unwrap().next().unwrap().unwrap().path();
        std::fs::write(&file, "<html>").unwrap();
        is_right(&d.dem(&request()).unwrap());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        std::fs::remove_dir_all(&d.cache).ok();
    }

    /// These wait on the clock, on a connection or on a program: CI leaves them out (`--skip real_time::`).
    mod real_time {
        use super::*;

        #[test]
        fn a_tile_that_the_server_never_finishes_comes_in_parts() {
            let scripts: [(&str, Script); 2] = [
                ("silence", |_, w| if w > 600 { SILENCE } else { 200 }),
                ("half", |_, w| if w > 600 { HALF } else { 200 }),
            ];
            for (name, script) in scripts {
                let (address, asked) = server(script);
                let mut d = downloader(name, &address);
                d.agent = agent(Duration::from_secs(3));
                is_right(&d.dem(&request()).unwrap());
                assert_eq!(asked.load(Ordering::SeqCst), 1 + 4, "{name}: the whole tile is tried once");
                std::fs::remove_dir_all(&d.cache).ok();
            }
        }
    }
}

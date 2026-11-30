//! The renderer's benchmark: each scene held at the same views, a few seconds each, and what each
//! view costs a frame.
//!
//! It runs `sim001_view --capture` once a scene (`capture` holds each view and logs its frame
//! times) and puts the views side by side, one column a scene. With `--gpu` the viewer runs under
//! Instruments (Metal Application and GPU, launched by `xctrace`, since it cannot attach here) and
//! each view's GPU time is split into the passes that spent it: a GPU interval belongs to a view
//! if it began while the view was held (`view NAME held START..END ms`, against the trace's start).
//! Bevy's own pass timers cannot do this on Apple GPUs, which time only at a pass's ends.
//!
//! The window is paced by the display (60 fps on macOS, even with vsync off), so the default is
//! full scale (`SIM001_SCALE=1.0`), where the views are slower than that and the time is the
//! renderer's.

use crate::limit::{Ended, run as run_limited};
use quick_xml::events::Event;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The views every scene is held at: `NAME=x,agl,z,tx,tagl,tz,fov` (`capture`). The overview,
/// the street and the lift look at the village (where the valley has none, at its meadow); the
/// field and the forest are the same in all three.
pub const VIEWS: [(&str, &str); 5] = [
    ("overview", "280,140,330,650,5,760,55"),
    ("street", "540,2,660,700,4,740,65"),
    ("lift", "640,60,680,1080,90,1150,55"),
    ("field", "-20,2,-150,60,20,300,60"),
    ("forest", "-300,3,300,-500,10,520,60"),
];

pub const SCENES: [&str; 3] = ["valley", "village", "winter"];

#[derive(Debug, Clone)]
pub struct Options {
    pub scenes: Vec<String>,
    pub views: Vec<String>,
    pub scale: f32,
    pub settle: u32,
    pub gpu: bool,
    pub keep: bool,
    pub out: PathBuf,
}

impl Options {
    /// From `bench`'s arguments: `--scene NAME`, `--view NAME` (each more than once), `--scale F`,
    /// `--settle S`, `--gpu`, `--keep`, `--out DIR`.
    pub fn parse(args: &[String], root: &Path) -> Result<Options, String> {
        let all = |flag: &str| -> Vec<String> {
            args.iter().enumerate().filter(|(_, a)| *a == flag).filter_map(|(i, _)| args.get(i + 1).cloned()).collect()
        };
        let one = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
        let mut scenes = all("--scene");
        if scenes.is_empty() {
            scenes = SCENES.iter().map(|s| s.to_string()).collect();
        }
        if let Some(s) = scenes.iter().find(|s| !SCENES.contains(&s.as_str())) {
            return Err(format!("no scene {s}: the scenes are {}", SCENES.join(", ")));
        }
        let mut views = all("--view");
        if views.is_empty() {
            views = VIEWS.iter().map(|(n, _)| n.to_string()).collect();
        }
        if let Some(v) = views.iter().find(|v| !VIEWS.iter().any(|(n, _)| n == v)) {
            let names: Vec<&str> = VIEWS.iter().map(|(n, _)| *n).collect();
            return Err(format!("no view {v}: the views are {}", names.join(", ")));
        }
        let scale = match one("--scale") {
            Some(s) => s.parse::<f32>().map_err(|_| format!("--scale {s}: expected a number"))?,
            None => 1.0,
        };
        let settle = match one("--settle") {
            Some(s) => s.parse::<u32>().map_err(|_| format!("--settle {s}: expected whole seconds"))?,
            None => 8,
        };
        let out = one("--out").map_or_else(|| root.join("target/bench"), PathBuf::from);
        Ok(Options {
            scenes,
            views,
            scale,
            settle: settle.max(3),
            gpu: args.iter().any(|a| a == "--gpu"),
            keep: args.iter().any(|a| a == "--keep"),
            out,
        })
    }
}

/// One view's frame times, from `capture`'s log.
#[derive(Debug, Clone, PartialEq)]
pub struct Frames {
    pub mean_ms: f32,
    pub p95_ms: f32,
    pub worst_ms: f32,
}

/// One view's GPU time: in all, and by pass (ms a frame).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gpu {
    pub frames: u32,
    /// The time the GPU was busy with the viewer's work, a frame.
    pub busy_ms: f32,
    pub passes: BTreeMap<String, f32>,
}

#[derive(Debug, Default)]
struct Scene {
    frames: BTreeMap<String, Frames>,
    held: BTreeMap<String, (u64, u64)>,
    gpu: BTreeMap<String, Gpu>,
    error: Option<String>,
}

pub fn run(root: &Path, o: &Options) -> i32 {
    eprintln!("bench: building the viewer");
    let build = run_limited(
        Command::new("cargo").current_dir(root).args(["build", "--release", "-q", "-p", "visualization_viewer"]),
        Duration::from_secs(3600),
    );
    if build != Ended::Exited(0) {
        eprintln!("bench: the viewer did not build ({build:?})");
        return 1;
    }
    let viewer = root.join("target/release/sim001_view");
    let mut scenes = Vec::new();
    for name in &o.scenes {
        eprintln!("bench: {name}{}", if o.gpu { " (under Instruments: a few minutes)" } else { "" });
        let s = bench_scene(&viewer, name, o);
        if let Some(e) = &s.error {
            eprintln!("bench: {name}: {e}");
        }
        scenes.push((name.clone(), s));
    }
    let report = report(o, &scenes);
    println!("{report}");
    let path = o.out.join("bench.md");
    std::fs::write(&path, &report).ok();
    eprintln!("bench: written to {}", path.display());
    i32::from(scenes.iter().any(|(_, s)| s.error.is_some()))
}

fn bench_scene(viewer: &Path, scene: &str, o: &Options) -> Scene {
    let dir = o.out.join(scene);
    std::fs::create_dir_all(&dir).ok();
    let log = dir.join("view.log");
    let trace = dir.join("gpu.trace");
    let mut args: Vec<String> = vec!["--scene".into(), scene.into(), "--capture".into(), dir.display().to_string()];
    for (n, at) in VIEWS.iter().filter(|(n, _)| o.views.iter().any(|v| v == n)) {
        args.push("--at".into());
        args.push(format!("{n}={at}"));
    }
    let env = [("SIM001_SCALE", format!("{}", o.scale)), ("SIM001_SETTLE", o.settle.to_string())];
    let mut cmd;
    if o.gpu {
        std::fs::remove_dir_all(&trace).ok();
        cmd = Command::new("xcrun");
        cmd.args(["xctrace", "record", "--instrument", "Metal Application", "--instrument", "GPU"]);
        for (k, v) in &env {
            cmd.arg("--env").arg(format!("{k}={v}"));
        }
        cmd.arg("--output").arg(&trace).args(["--target-stdout", "-", "--launch", "--"]).arg(viewer).args(&args);
    } else {
        cmd = Command::new(viewer);
        cmd.args(&args).envs(env.iter().map(|(k, v)| (*k, v.as_str())));
    }
    let Ok(file) = std::fs::File::create(&log) else {
        return Scene { error: Some(format!("cannot write {}", log.display())), ..Scene::default() };
    };
    cmd.stdout(file.try_clone().map_or(Stdio::null(), Stdio::from)).stderr(Stdio::from(file));
    // Loading, each view, and (under Instruments) saving the trace, which is minutes.
    let limit = 120 + o.views.len() as u64 * (u64::from(o.settle) + 3) + if o.gpu { 900 } else { 0 };
    let ended = run_limited(&mut cmd, Duration::from_secs(limit));
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let mut s = parse_log(&text);
    if ended != Ended::Exited(0) {
        s.error = Some(format!("the viewer ended {ended:?} (its log: {})", log.display()));
        return s;
    }
    if o.gpu {
        match gpu_of(&trace, &s.held, &dir) {
            Ok(g) => s.gpu = g,
            Err(e) => s.error = Some(e),
        }
        if !o.keep {
            std::fs::remove_dir_all(&trace).ok();
        }
    }
    s
}

/// `capture`'s lines: `view NAME: N frames, mean X ms (F fps), 95th Y ms, worst Z ms` and
/// `view NAME held START..END ms`.
fn parse_log(text: &str) -> Scene {
    let mut s = Scene::default();
    for line in text.lines().map(strip_ansi) {
        let Some(rest) = line.split_once("view ").map(|(_, r)| r) else { continue };
        if let Some((name, t)) = rest.split_once(": ")
            && !name.contains(' ')
        {
            let num = |key: &str| -> Option<f32> {
                let after = t.split_once(key)?.1.trim_start();
                after.split_whitespace().next()?.parse().ok()
            };
            if let (Some(mean), Some(p95), Some(worst)) = (num("mean"), num("95th"), num("worst")) {
                s.frames.insert(name.to_string(), Frames { mean_ms: mean, p95_ms: p95, worst_ms: worst });
            }
        } else if let Some((name, t)) = rest.split_once(" held ")
            && let Some((a, b)) = t.trim_end_matches(" ms").split_once("..")
            && let (Ok(a), Ok(b)) = (a.trim().parse(), b.trim().parse())
        {
            s.held.insert(name.to_string(), (a, b));
        }
    }
    s
}

fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn gpu_of(trace: &Path, held: &BTreeMap<String, (u64, u64)>, dir: &Path) -> Result<BTreeMap<String, Gpu>, String> {
    if held.is_empty() {
        return Err("the viewer logged no views".into());
    }
    let toc = Command::new("xcrun")
        .args(["xctrace", "export", "--toc", "--input"])
        .arg(trace)
        .output()
        .map_err(|e| format!("xctrace: {e}"))?;
    let toc = String::from_utf8_lossy(&toc.stdout);
    let start = toc
        .split_once("<start-date>")
        .and_then(|(_, r)| r.split_once("</start-date>"))
        .and_then(|(d, _)| epoch_ms_of(d))
        .ok_or("the trace has no start date")?;
    let xml = dir.join("gpu.xml");
    let export = run_limited(
        Command::new("xcrun")
            .args(["xctrace", "export", "--input"])
            .arg(trace)
            .args(["--xpath", r#"/trace-toc/run[@number="1"]/data/table[@schema="metal-gpu-intervals"]"#, "--output"])
            .arg(&xml)
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
        Duration::from_secs(600),
    );
    if export != Ended::Exited(0) {
        return Err(format!("exporting the trace's GPU intervals: {export:?}"));
    }
    let windows: Vec<(String, f64, f64)> =
        held.iter().map(|(n, &(a, b))| (n.clone(), (a - start) as f64 / 1e3, (b - start) as f64 / 1e3)).collect();
    let file = std::fs::File::open(&xml).map_err(|e| e.to_string())?;
    let g = per_view(std::io::BufReader::new(file), &windows);
    std::fs::remove_file(&xml).ok();
    let g = g?;
    // With no main pass found, the passes' names were not read: the figures would be nonsense.
    if let Some((view, _)) = g.iter().find(|(_, g)| g.frames == 0) {
        return Err(format!("no frames of {view} in the trace (no main pass among its GPU intervals)"));
    }
    Ok(g)
}

/// `2026-11-29T10:09:52.606-08:00` in ms since the Unix epoch.
pub fn epoch_ms_of(date: &str) -> Option<u64> {
    let d = date.trim();
    let (day, rest) = d.split_once('T')?;
    let mut ymd = day.split('-').map(|p| p.parse::<i64>());
    let (y, m, dd) = (ymd.next()?.ok()?, ymd.next()?.ok()?, ymd.next()?.ok()?);
    // The zone: Z, or ±hh:mm after the time.
    let (time, offset_min) = if let Some(t) = rest.strip_suffix('Z') {
        (t, 0)
    } else {
        let at = rest.rfind(['+', '-'])?;
        let (t, z) = rest.split_at(at);
        let sign = if z.starts_with('-') { -1 } else { 1 };
        let (h, mi) = z[1..].split_once(':')?;
        (t, sign * (h.parse::<i64>().ok()? * 60 + mi.parse::<i64>().ok()?))
    };
    let mut hms = time.split(':');
    let (h, mi, s) =
        (hms.next()?.parse::<i64>().ok()?, hms.next()?.parse::<i64>().ok()?, hms.next()?.parse::<f64>().ok()?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + dd - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 - offset_min * 60;
    u64::try_from(secs * 1000 + (s * 1000.0).round() as i64).ok()
}

/// A pass's name as the report shows it: before any `:`, with numbers (cascades, lights) as `N`.
fn pass_name(label: &str) -> String {
    let label = label.split(':').next().unwrap_or("").trim();
    label
        .split('_')
        .map(|w| if !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()) { "N" } else { w })
        .collect::<Vec<_>>()
        .join("_")
}

/// A value in Instruments' export: its `fmt`, its text, and the text of a `<string>` inside it.
#[derive(Clone, Default)]
struct Value {
    fmt: String,
    text: String,
    string: String,
}

/// The GPU intervals of `metal-gpu-intervals` (Instruments' XML export), by view: each interval
/// that began in a view's window (s since the trace began) counts for it. The columns used: 0
/// the start (ns), 1 the duration (ns), 2 the channel (Vertex, Fragment, Compute), 6 the encoder's
/// label and 10 the process (only the viewer's own work counts).
fn per_view(input: impl std::io::BufRead, windows: &[(String, f64, f64)]) -> Result<BTreeMap<String, Gpu>, String> {
    let mut reader = quick_xml::Reader::from_reader(input);
    let mut buf = Vec::new();
    let mut ids: HashMap<String, Value> = HashMap::new();
    // Within a row: its columns so far, and the element being read (a column, or a string in one).
    let mut row: Option<Vec<Value>> = None;
    let mut stack: Vec<(Option<String>, Value)> = Vec::new();
    let mut busy: Vec<Vec<(f64, f64)>> = vec![Vec::new(); windows.len()];
    let mut out: Vec<Gpu> = vec![Gpu::default(); windows.len()];
    let attr = |e: &quick_xml::events::BytesStart, key: &[u8]| -> Option<String> {
        e.try_get_attribute(key)
            .ok()
            .flatten()
            .and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok().map(|v| v.into_owned()))
    };
    loop {
        let event = reader.read_event_into(&mut buf).map_err(|e| format!("the GPU trace's XML: {e}"))?;
        match event {
            Event::Eof => break,
            Event::Start(e) if e.local_name().as_ref() == b"row" && stack.is_empty() => row = Some(Vec::new()),
            Event::Start(e) if row.is_some() => {
                let id = attr(&e, b"id");
                let mut v = attr(&e, b"ref").and_then(|r| ids.get(&r).cloned()).unwrap_or_default();
                if let Some(f) = attr(&e, b"fmt") {
                    v.fmt = f;
                }
                stack.push((id, v));
            }
            Event::Empty(e) if row.is_some() => {
                let id = attr(&e, b"id");
                let mut v = attr(&e, b"ref").and_then(|r| ids.get(&r).cloned()).unwrap_or_default();
                if let Some(f) = attr(&e, b"fmt") {
                    v.fmt = f;
                }
                if let Some(id) = id {
                    ids.insert(id, v.clone());
                }
                close(&mut stack, &mut row, v, e.local_name().as_ref() == b"string");
            }
            Event::Text(t) if !stack.is_empty() => {
                if let Ok(s) = t.decode() {
                    stack.last_mut().unwrap().1.text.push_str(&s);
                }
            }
            Event::GeneralRef(r) if !stack.is_empty() => {
                let c = match r.as_ref() {
                    b"amp" => "&",
                    b"lt" => "<",
                    b"gt" => ">",
                    b"quot" => "\"",
                    b"apos" => "'",
                    _ => "",
                };
                stack.last_mut().unwrap().1.text.push_str(c);
            }
            Event::End(e) if row.is_some() => {
                if let Some((id, v)) = stack.pop() {
                    if let Some(id) = id {
                        ids.insert(id, v.clone());
                    }
                    close(&mut stack, &mut row, v, e.local_name().as_ref() == b"string");
                } else if e.local_name().as_ref() == b"row" {
                    let cols = row.take().unwrap_or_default();
                    count(&cols, windows, &mut out, &mut busy);
                }
            }
            _ => {}
        }
        buf.clear();
    }
    for (g, mut b) in out.iter_mut().zip(busy) {
        b.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut total = 0.0;
        let mut cur: Option<(f64, f64)> = None;
        for (a, e) in b {
            match cur {
                Some((s, ce)) if a <= ce => cur = Some((s, ce.max(e))),
                _ => {
                    if let Some((s, ce)) = cur {
                        total += ce - s;
                    }
                    cur = Some((a, e));
                }
            }
        }
        if let Some((s, ce)) = cur {
            total += ce - s;
        }
        let n = g.frames.max(1) as f32;
        g.busy_ms = (total * 1e3) as f32 / n;
        for v in g.passes.values_mut() {
            *v /= n;
        }
    }
    Ok(windows.iter().map(|(n, _, _)| n.clone()).zip(out).collect())
}

/// An element in a row is done: a column joins the row; a string inside a column gives the
/// column its text.
fn close(stack: &mut [(Option<String>, Value)], row: &mut Option<Vec<Value>>, v: Value, is_string: bool) {
    match stack.last_mut() {
        // A label is several strings (the name, then its decorations): the first is the name.
        Some((_, parent)) if is_string && parent.string.is_empty() => {
            parent.string = if v.text.is_empty() { v.string } else { v.text }
        }
        Some(_) => {}
        None => {
            if let Some(r) = row.as_mut() {
                r.push(v);
            }
        }
    }
}

fn count(cols: &[Value], windows: &[(String, f64, f64)], out: &mut [Gpu], busy: &mut [Vec<(f64, f64)>]) {
    let get = |i: usize| cols.get(i);
    let (Some(start), Some(dur)) = (
        get(0).and_then(|v| v.text.trim().parse::<f64>().ok()),
        get(1).and_then(|v| v.text.trim().parse::<f64>().ok()),
    ) else {
        return;
    };
    if !get(10).is_some_and(|p| p.fmt.contains("sim001")) {
        return;
    }
    let (start, dur) = (start / 1e9, dur / 1e9);
    let Some(w) = windows.iter().position(|(_, a, b)| (*a..*b).contains(&start)) else { return };
    let label = get(6).map(|v| if v.string.is_empty() { v.fmt.clone() } else { v.string.clone() }).unwrap_or_default();
    let name = pass_name(&label);
    let channel = get(2).map(|v| v.fmt.as_str()).unwrap_or("");
    if name.starts_with("main_opaque_pass") && channel == "Fragment" {
        out[w].frames += 1;
    }
    *out[w].passes.entry(name).or_default() += (dur * 1e3) as f32;
    busy[w].push((start, start + dur));
}

fn report(o: &Options, scenes: &[(String, Scene)]) -> String {
    let mut r = String::new();
    let _ = writeln!(r, "# Benchmark: {} at scale {}, each view held {} s\n", o.scenes.join(", "), o.scale, o.settle);
    let header = |r: &mut String, first: &str| {
        let _ = writeln!(r, "| {first} | {} |", scenes.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(" | "));
        let _ = writeln!(r, "| --- |{}", " ---: |".repeat(scenes.len()));
    };
    let _ = writeln!(r, "Frame time, mean ms (95th percentile):\n");
    header(&mut r, "view");
    for v in &o.views {
        let cells: Vec<String> = scenes
            .iter()
            .map(|(_, s)| s.frames.get(v).map_or("–".into(), |f| format!("{:.1} ({:.1})", f.mean_ms, f.p95_ms)))
            .collect();
        let _ = writeln!(r, "| {v} | {} |", cells.join(" | "));
    }
    if o.gpu {
        let _ = writeln!(r, "\nGPU busy, ms a frame:\n");
        header(&mut r, "view");
        for v in &o.views {
            let cells: Vec<String> =
                scenes.iter().map(|(_, s)| s.gpu.get(v).map_or("–".into(), |g| format!("{:.1}", g.busy_ms))).collect();
            let _ = writeln!(r, "| {v} | {} |", cells.join(" | "));
        }
        for (name, s) in scenes {
            if s.gpu.is_empty() {
                continue;
            }
            // The passes that cost most in any view, dearest first.
            let mut dearest: BTreeMap<&str, f32> = BTreeMap::new();
            for g in s.gpu.values() {
                for (p, ms) in &g.passes {
                    let e = dearest.entry(p).or_default();
                    *e = e.max(*ms);
                }
            }
            let mut passes: Vec<(&str, f32)> = dearest.into_iter().filter(|(_, ms)| *ms >= 0.2).collect();
            passes.sort_by(|a, b| b.1.total_cmp(&a.1));
            let _ = writeln!(r, "\n{name}, GPU ms a frame by pass:\n");
            let _ = writeln!(r, "| pass | {} |", o.views.join(" | "));
            let _ = writeln!(r, "| --- |{}", " ---: |".repeat(o.views.len()));
            for (p, _) in passes {
                let cells: Vec<String> = o
                    .views
                    .iter()
                    .map(|v| s.gpu.get(v).and_then(|g| g.passes.get(p)).map_or("–".into(), |ms| format!("{ms:.2}")))
                    .collect();
                let _ = writeln!(r, "| {p} | {} |", cells.join(" | "));
            }
        }
    }
    for (name, s) in scenes {
        if let Some(e) = &s.error {
            let _ = writeln!(r, "\n{name}: {e}");
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_capture_log_gives_each_views_frame_times_and_when_it_was_held() {
        let log = "\u{1b}[2m2026\u{1b}[0m INFO capture: view street: 936 frames, mean 25.7 ms (38.9 fps), 95th 28.0 ms, worst 31.7 ms\n\
                   INFO capture: view street held 1795975335000..1795975342000 ms\n";
        let s = parse_log(log);
        assert_eq!(s.frames["street"], Frames { mean_ms: 25.7, p95_ms: 28.0, worst_ms: 31.7 });
        assert_eq!(s.held["street"], (1_795_975_335_000, 1_795_975_342_000));
    }

    #[test]
    fn a_dated_trace_start_is_in_ms_since_the_epoch() {
        assert_eq!(epoch_ms_of("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(epoch_ms_of("2026-11-29T10:09:52.606-08:00"), Some(1_795_975_792_606));
        assert_eq!(epoch_ms_of("2026-11-29T18:09:52.606+00:00"), Some(1_795_975_792_606));
    }

    #[test]
    fn passes_are_named_without_their_numbers() {
        assert_eq!(pass_name("shadow_directional_light_3_cascade_1"), "shadow_directional_light_N_cascade_N");
        assert_eq!(pass_name("main_opaque_pass_3d: 0x1"), "main_opaque_pass_3d");
        assert_eq!(pass_name("clouds_march"), "clouds_march");
    }

    #[test]
    fn gpu_intervals_count_for_the_view_held_when_they_began() {
        // Two frames in the street's window (1 to 2 s), one interval later, and one of another
        // process's; labels both inline and by reference, as Instruments writes them.
        let xml = r#"<trace-query-result><node><schema name="metal-gpu-intervals"/>
<row><start-time id="1">1100000000</start-time><duration id="2">4000000</duration><gpu-channel-name id="3" fmt="Fragment"/><a/><b/><c/><formatted-label id="4" fmt="x"><string id="5">main_opaque_pass_3d</string><narrative-text> </narrative-text><string id="9">(Clear)</string></formatted-label><d/><e/><f/><process id="6" fmt="sim001_view (1)"/></row>
<row><start-time>1101000000</start-time><duration>2000000</duration><gpu-channel-name id="7" fmt="Compute"/><a/><b/><c/><formatted-label fmt="y"><string id="8">clouds_march</string></formatted-label><d/><e/><f/><process ref="6"/></row>
<row><start-time>1500000000</start-time><duration ref="2"/><gpu-channel-name ref="3"/><a/><b/><c/><formatted-label ref="4"/><d/><e/><f/><process ref="6"/></row>
<row><start-time>1600000000</start-time><duration ref="2"/><gpu-channel-name ref="3"/><a/><b/><c/><formatted-label ref="4"/><d/><e/><f/><process fmt="WindowServer (2)"/></row>
<row><start-time>2500000000</start-time><duration ref="2"/><gpu-channel-name ref="3"/><a/><b/><c/><formatted-label ref="4"/><d/><e/><f/><process ref="6"/></row>
</node></trace-query-result>"#;
        let g = per_view(xml.as_bytes(), &[("street".into(), 1.0, 2.0)]).unwrap();
        let s = &g["street"];
        assert_eq!(s.frames, 2);
        assert!((s.passes["main_opaque_pass_3d"] - 4.0).abs() < 1e-4, "{:?}", s.passes);
        assert!((s.passes["clouds_march"] - 1.0).abs() < 1e-4, "{:?}", s.passes);
        // Busy: 1.100-1.104 (the march inside it) and 1.500-1.504: 8 ms over two frames.
        assert!((s.busy_ms - 4.0).abs() < 1e-3, "{}", s.busy_ms);
    }
}

#[cfg(test)]
mod real_export {
    /// A real export, when there is one to hand: `SIM001_GPU_XML=FILE cargo test -p sim001_tasks -- --ignored`.
    #[test]
    #[ignore]
    fn a_real_export() {
        let Ok(path) = std::env::var("SIM001_GPU_XML") else { return };
        let f = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        let g = super::per_view(f, &[("all".into(), 20.0, 26.0)]).unwrap();
        let g = &g["all"];
        eprintln!("{} frames, busy {} ms", g.frames, g.busy_ms);
        for (p, ms) in &g.passes {
            eprintln!("{ms:8.2} {p}");
        }
    }
}

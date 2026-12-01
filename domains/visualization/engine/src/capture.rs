//! Pictures of the scene from views set by hand: to hold the renderer up against photos of a
//! real field, and to make pictures for camera-based systems to learn from.
//!
//! Once the world has loaded, each view is held still until the ray tracer has settled, then the
//! 3D view (at full resolution, with no HUD) is saved as `<dir>/<name>.png`. The app exits after
//! the last one.
//!
//! Each view's frame times while it is held (from its second second on) are logged with its
//! picture: `SIM001_SETTLE=10` holds each view ten seconds, a benchmark of what it shows. The
//! times they were held over are logged too (`view NAME held START..END ms`, since the Unix epoch),
//! so that `tasks bench --gpu` can find each view in a GPU trace.

use crate::camera::{PinnedView, RenderScale, View};
use crate::loading::AppState;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use std::path::PathBuf;

#[derive(Resource, Clone)]
pub struct Capture {
    pub dir: PathBuf,
    pub views: Vec<(String, View)>,
    /// How long each view is held before its picture, so the lighting and the anti-aliasing
    /// settle.
    pub settle_secs: f32,
}

#[derive(Resource, Default)]
struct Progress {
    next: usize,
    held: f32,
    /// Time since the last picture was asked for.
    done: f32,
    /// The frame times (s) while this view has been held, after its first second.
    frames: Vec<f32>,
    /// When those frames began, in ms since the Unix epoch.
    since_ms: u128,
}

/// Now, in ms since the Unix epoch: for a tool that lines the benchmark up with a GPU trace.
fn epoch_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// The views of every `--at NAME=x,agl,z,tx,tagl,tz[,fov]` in `args` (a view with no name is
/// `view`).
pub fn views_from_args(args: &[String]) -> Vec<(String, View)> {
    args.iter()
        .enumerate()
        .filter(|(_, a)| *a == "--at")
        .filter_map(|(i, _)| args.get(i + 1))
        .map(|s| {
            let (name, v) = s.split_once('=').unwrap_or(("view", s));
            (
                name.to_string(),
                View::parse(v).unwrap_or_else(|| panic!("--at {s}: expected NAME=x,agl,z,tx,tagl,tz[,fov]")),
            )
        })
        .collect()
}

pub fn plugin(app: &mut App, capture: Capture) {
    std::fs::create_dir_all(&capture.dir).ok();
    // Old pictures would look like new ones saved.
    for (name, _) in &capture.views {
        std::fs::remove_file(capture.dir.join(format!("{name}.png"))).ok();
    }
    app.insert_resource(capture)
        .init_resource::<Progress>()
        .add_systems(Update, step.run_if(in_state(AppState::Running)));
}

fn step(
    mut commands: Commands,
    time: Res<Time>,
    real: Res<Time<Real>>,
    capture: Res<Capture>,
    mut progress: ResMut<Progress>,
    mut pinned: ResMut<PinnedView>,
    mut scale: ResMut<RenderScale>,
    mut exit: MessageWriter<AppExit>,
    draws: Draws,
    diagnostics: Option<Res<bevy::diagnostic::DiagnosticsStore>>,
) {
    // Full resolution: the pictures are for looking at closely. (SIM001_SCALE renders at a
    // fraction instead, to compare the upscaling with a full-size picture; or at up to twice the
    // size, to load the GPU past the display's 60 Hz and time what a view costs.)
    scale.auto = false;
    scale.scale =
        std::env::var("SIM001_SCALE").ok().and_then(|v| v.parse::<f32>().ok()).map_or(1.0, |s| s.clamp(0.1, 2.0));
    let Some((name, view)) = capture.views.get(progress.next) else {
        // Saving happens a few frames later, on another thread: wait for the last file.
        progress.done += time.delta_secs();
        let saved = capture.views.last().is_none_or(|(name, _)| capture.dir.join(format!("{name}.png")).exists());
        if (saved && progress.done > 1.0) || progress.done > 20.0 {
            exit.write(AppExit::Success);
        }
        return;
    };
    if pinned.0 != Some(*view) {
        pinned.0 = Some(*view);
        progress.held = 0.0;
        progress.frames.clear();
        return;
    }
    progress.held += time.delta_secs();
    if progress.held > 1.0 {
        if progress.frames.is_empty() {
            progress.since_ms = epoch_ms();
        }
        progress.frames.push(real.delta_secs());
    }
    if progress.held >= capture.settle_secs {
        let path = capture.dir.join(format!("{name}.png"));
        info!("capture {}", path.display());
        if let Some(t) = frame_times(&progress.frames) {
            info!("view {name}: {t}");
            info!("view {name} draws: {}", draws.report());
            if let Some(passes) = pass_times(diagnostics.as_deref()) {
                info!("view {name} passes: {passes}");
            }
            info!("view {name} held {}..{} ms", progress.since_ms, epoch_ms());
        }
        commands.spawn(Screenshot::image(scale.image.clone())).observe(save_to_disk(path));
        progress.next += 1;
    }
}

/// What the main camera draws, and what the sun's shadow cascades draw again: mesh entities, the
/// batches they fall into (one a mesh and material), their triangles, and the alpha-blended ones.
/// With `SIM001_DRAWS_BY_NAME=1`, the dearest named parts too (`-` the unnamed).
#[derive(bevy::ecs::system::SystemParam)]
pub struct Draws<'w, 's> {
    camera:
        Query<'w, 's, (Entity, &'static bevy::camera::visibility::VisibleEntities), With<crate::camera::MainCamera>>,
    sun: Query<'w, 's, &'static bevy::camera::visibility::CascadesVisibleEntities>,
    drawn: Query<'w, 's, (&'static Mesh3d, Option<&'static MeshMaterial3d<StandardMaterial>>, Option<&'static Name>)>,
    meshes: Res<'w, Assets<Mesh>>,
    materials: Res<'w, Assets<StandardMaterial>>,
}

impl Draws<'_, '_> {
    fn count(&self, entities: &[Entity]) -> String {
        let mut batches = std::collections::HashSet::new();
        let (mut tris, mut blend) = (0usize, 0usize);
        let mut by_name: std::collections::HashMap<String, (usize, usize)> = Default::default();
        for (e, (mesh, mat, name)) in entities.iter().filter_map(|e| Some((*e, self.drawn.get(*e).ok()?))) {
            // A mesh with another kind of material is a batch of its own, as far as is known here.
            batches.insert((mesh.0.id(), mat.map_or(Err(e), |m| Ok(m.0.id()))));
            // Meshes kept only on the GPU cannot be counted here.
            let t = self.meshes.get(&mesh.0).map_or(0, |m| m.try_indices().map_or(0, |i| i.len()) / 3);
            tris += t;
            if mat.and_then(|m| self.materials.get(&m.0)).is_some_and(|m| matches!(m.alpha_mode, AlphaMode::Blend)) {
                blend += 1;
            }
            let g = by_name
                .entry(name.map_or(if mat.is_some() { "-" } else { "other" }.into(), |n| n.to_string()))
                .or_default();
            g.0 += 1;
            g.1 += t;
        }
        let mut out =
            format!("{} entities, {} batches, {}k tris, {} blended", entities.len(), batches.len(), tris / 1000, blend);
        if std::env::var_os("SIM001_DRAWS_BY_NAME").is_some() {
            let mut v: Vec<_> = by_name.into_iter().collect();
            v.sort_by(|a, b| b.1.1.cmp(&a.1.1).then(b.1.0.cmp(&a.1.0)));
            for (n, (c, t)) in v.iter().take(12) {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!(" [{n}: {c} x, {}k]", t / 1000));
            }
        }
        out
    }

    pub fn report(&self) -> String {
        let Ok((cam, visible)) = self.camera.single() else { return "no camera".into() };
        let mut out = format!("camera {}", self.count(visible.get(std::any::TypeId::of::<Mesh3d>())));
        for cascades in &self.sun {
            for (k, c) in cascades.entities.get(&cam).into_iter().flatten().enumerate() {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("; cascade {k} {}", self.count(&c.entities)));
            }
        }
        out
    }
}

/// The time each render pass takes to record on the CPU (with `RenderDiagnosticsPlugin`,
/// `SIM001_PASS_TIMES=1`), the dearest first, and their sum. (Apple's GPUs give Bevy no time
/// stamps, so their GPU time is not known here.)
fn pass_times(store: Option<&bevy::diagnostic::DiagnosticsStore>) -> Option<String> {
    const SUFFIX: &str = "/elapsed_cpu";
    let mut passes: Vec<(String, f64)> = store?
        .iter()
        .filter(|d| d.path().as_str().starts_with("render/") && d.path().as_str().ends_with(SUFFIX))
        .filter_map(|d| {
            Some((d.path().as_str().trim_start_matches("render/").trim_end_matches(SUFFIX).to_string(), d.average()?))
        })
        .collect();
    if passes.is_empty() {
        return None;
    }
    passes.sort_by(|a, b| b.1.total_cmp(&a.1));
    let total: f64 = passes.iter().filter(|(p, _)| !p.contains('/')).map(|(_, t)| t).sum();
    let top: Vec<String> = passes.iter().take(10).map(|(p, t)| format!("{p} {t:.2}")).collect();
    Some(format!("total {total:.2} ms: {}", top.join(", ")))
}

/// Frame times (s) as the benchmark reports them: the mean (and its frame rate), the 95th
/// percentile and the worst, in ms.
pub fn frame_times(frames: &[f32]) -> Option<String> {
    if frames.is_empty() {
        return None;
    }
    let mut sorted = frames.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mean = sorted.iter().sum::<f32>() / sorted.len() as f32;
    let p95 = sorted[((sorted.len() - 1) as f32 * 0.95) as usize];
    let worst = sorted[sorted.len() - 1];
    Some(format!(
        "{} frames, mean {:.1} ms ({:.1} fps), 95th {:.1} ms, worst {:.1} ms",
        sorted.len(),
        mean * 1000.0,
        1.0 / mean,
        p95 * 1000.0,
        worst * 1000.0
    ))
}

#[cfg(test)]
mod tests {
    use super::frame_times;

    #[test]
    fn the_benchmark_gives_the_mean_the_95th_and_the_worst() {
        let mut f = vec![0.016f32; 99];
        f.push(0.1);
        let s = frame_times(&f).unwrap();
        assert!(s.starts_with("100 frames, mean 16.8 ms"), "{s}");
        assert!(s.contains("95th 16.0 ms") && s.ends_with("worst 100.0 ms"), "{s}");
        assert!(frame_times(&[]).is_none());
    }
}

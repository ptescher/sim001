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
) {
    // Full resolution: the pictures are for looking at closely. (SIM001_SCALE renders at a
    // fraction instead, to compare the upscaling with a full-size picture.)
    scale.auto = false;
    scale.scale =
        std::env::var("SIM001_SCALE").ok().and_then(|v| v.parse::<f32>().ok()).map_or(1.0, |s| s.clamp(0.1, 1.0));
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
            info!("view {name} held {}..{} ms", progress.since_ms, epoch_ms());
        }
        commands.spawn(Screenshot::image(scale.image.clone())).observe(save_to_disk(path));
        progress.next += 1;
    }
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

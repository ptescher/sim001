//! `--serve`: the app starts a game server of its own (`towers_server`, built from the workspace)
//! and keeps it as long as it runs. The server stops its drones and exits when the app closes
//! its input (`--stop-with-stdin`): when the app quits, or starts a new game. With the cameras on,
//! it starts the 3D view of the game (`towers_view`) too, which sends the camera of each drone.

use crate::place::Place;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

pub struct Server {
    child: Child,
    /// Closing it stops the server.
    stdin: Option<ChildStdin>,
    /// The 3D view with the drones' cameras, and its input: closing that stops it.
    view: Option<(Child, ChildStdin)>,
}

fn place() -> Place {
    Place::from_env()
}

/// Builds the game server, and the 3D view with the cameras of the drones if `cameras` (a no-op
/// when they are up to date). In the app bundle they are built already.
pub fn build(cameras: bool) -> Result<(), String> {
    let place = place();
    let mut args = vec!["build", "--release"];
    if place.program("towers_server").1 {
        args.extend(["-p", "recreation_towers_server"]);
    }
    if cameras && place.program("towers_view").1 {
        args.extend(["-p", "recreation_towers_view"]);
    }
    if args.len() == 2 {
        return Ok(());
    }
    let ok = Command::new("cargo")
        .args(args)
        .current_dir(&place.home)
        .status()
        .map_err(|e| format!("can't run cargo: {e}"))?
        .success();
    if ok { Ok(()) } else { Err("the game server did not build".into()) }
}

/// Makes the map's picture of the valley if there is none yet (`towers_view --export-map`: it is
/// drawn from the 3D view's own world, so that it is the ground of the game). Needs the view built.
pub fn ensure_map(dir: &Path) -> Result<(), String> {
    if dir.join("terrain_map.png").exists() && dir.join("terrain_map.txt").exists() {
        return Ok(());
    }
    let ok = Command::new(place().program("towers_view").0)
        .arg("--export-map")
        .arg(dir)
        .status()
        .map_err(|e| format!("can't export the map: {e}"))?
        .success();
    if ok { Ok(()) } else { Err("the map did not export".into()) }
}

/// The first port from `preferred` up that nothing listens on.
pub fn free_port(preferred: u16) -> u16 {
    (preferred..=preferred.saturating_add(100))
        .find(|&p| std::net::TcpListener::bind(("0.0.0.0", p)).is_ok())
        .unwrap_or(preferred)
}

/// The ArduPlane with the AGENT mode: `SIM001_BIN` (the bundle's programs), else the checkout's
/// AGENT build.
fn agent_bin() -> PathBuf {
    std::env::var_os("SIM001_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| place().home.join(".ardupilot-agent/build/sitl/bin"))
}

/// The game server's log.
pub fn log_path() -> PathBuf {
    place().logs().join("server.log")
}

impl Server {
    /// Starts a game with `args` (`--blue person --red computer --speedup 1` ...), and the 3D view
    /// of it if `cameras`. What they print goes to `logs/towers/server.log` and `view.log`.
    pub fn start(args: &[String], cameras: bool) -> Result<Server, String> {
        let place = place();
        let program = place.program("towers_server").0;
        let logs = place.logs();
        let _ = std::fs::create_dir_all(&logs);
        let log = std::fs::File::create(logs.join("server.log")).map_err(|e| e.to_string())?;
        let err = log.try_clone().map_err(|e| e.to_string())?;
        let mut child = Command::new(&program)
            .args(args)
            .arg("--stop-with-stdin")
            .env("SIM001_BIN", agent_bin())
            // The game server finds its files (the ArduPilot parameters) where the app does.
            .env("SIM001_HOME", &place.home)
            .stdin(Stdio::piped())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(err))
            .spawn()
            .map_err(|e| format!("can't start {}: {e}", program.display()))?;
        let stdin = child.stdin.take();
        let seat_port = args.iter().position(|a| a == "--seat-port").and_then(|i| args.get(i + 1));
        let view = if cameras { Some(start_view(&logs, seat_port)?) } else { None };
        Ok(Server { child, stdin, view })
    }

    /// If the server has exited: why, from the end of its log.
    pub fn exited(&mut self) -> Option<String> {
        let status = self.child.try_wait().ok().flatten()?;
        let log = std::fs::read_to_string(log_path()).unwrap_or_default();
        let tail: Vec<&str> = log.lines().rev().take(3).collect();
        Some(format!("the game server exited ({status}): {}", tail.into_iter().rev().collect::<Vec<_>>().join(" / ")))
    }

    /// Stops the game: the server stops its drones and exits.
    pub fn stop(&mut self) {
        self.stdin = None;
        if let Some((mut view, stdin)) = self.view.take() {
            drop(stdin);
            for _ in 0..30 {
                if let Ok(Some(_)) = view.try_wait() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let _ = view.kill();
            let _ = view.wait();
        }
        for _ in 0..100 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The 3D view's arguments: it stops when its input closes, it takes its seat on the app's server,
/// and its window is hidden. The app is its screen, and a window on top of the app's makes macOS
/// throttle the app's drawing.
fn view_args(seat_port: Option<&String>) -> Vec<String> {
    let mut args = vec!["--stop-with-stdin".to_string(), "--hidden".to_string()];
    if let Some(port) = seat_port {
        args.extend(["--server".to_string(), format!("127.0.0.1:{port}")]);
    }
    args
}

/// Starts the 3D view of the game, which takes a spectator's seat on the server and serves the
/// drones' cameras (it stops when its input closes).
fn start_view(logs: &Path, seat_port: Option<&String>) -> Result<(Child, ChildStdin), String> {
    let program = place().program("towers_view").0;
    let log = std::fs::File::create(logs.join("view.log")).map_err(|e| e.to_string())?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let mut child = Command::new(&program)
        .args(view_args(seat_port))
        .stdin(Stdio::piped())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(err))
        .spawn()
        .map_err(|e| format!("can't start {}: {e}", program.display()))?;
    let stdin = child.stdin.take().ok_or("no input to the 3D view")?;
    Ok((child, stdin))
}

/// `--fly`: the game server's arguments, with a computer commander on each team.
pub fn fly_server_args(seat_port: Option<&String>, speedup: &str) -> Vec<String> {
    let mut args: Vec<String> =
        ["--blue", "computer", "--red", "computer", "--speedup", speedup].map(String::from).into();
    if let Some(port) = seat_port {
        args.extend(["--seat-port".to_string(), port.clone()]);
    }
    args
}

/// `--fly`: the cockpit's arguments. Its window is the pilot's screen, so it is not hidden.
pub fn cockpit_args(fly: &str, seat_port: Option<&String>) -> Vec<String> {
    let mut args = vec!["--fly".to_string(), fly.to_string()];
    if let Some(port) = seat_port {
        args.extend(["--server".to_string(), format!("127.0.0.1:{port}")]);
    }
    args
}

/// `--fly`: runs the cockpit until its window closes. The game stops with it (the caller drops
/// the server). Its output goes to `logs/towers/cockpit.log`.
pub fn fly(fly: &str, seat_port: Option<&String>) -> Result<(), String> {
    let program = place().program("towers_view").0;
    let logs = place().logs();
    let log = std::fs::File::create(logs.join("cockpit.log")).map_err(|e| e.to_string())?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let status = Command::new(&program)
        .args(cockpit_args(fly, seat_port))
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(err))
        .status()
        .map_err(|e| format!("can't start {}: {e}", program.display()))?;
    if status.success() {
        Ok(())
    } else {
        let log = std::fs::read_to_string(logs.join("cockpit.log")).unwrap_or_default();
        let tail: Vec<&str> = log.lines().rev().take(3).collect();
        Err(format!("the cockpit exited ({status}): {}", tail.into_iter().rev().collect::<Vec<_>>().join(" / ")))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;

    #[test]
    fn the_app_starts_the_3d_view_with_its_window_hidden() {
        // The app is the view's screen: a window on top of the app's makes macOS throttle the app's
        // drawing (plans/battlefield-latency-results.md).
        let args = view_args(Some(&"5960".to_string()));
        assert!(args.iter().any(|a| a == "--hidden"), "{args:?}");
        assert!(args.windows(2).any(|w| w[0] == "--server" && w[1] == "127.0.0.1:5960"), "{args:?}");
    }
}

#[cfg(test)]
mod fly_tests {
    use super::*;

    #[test]
    fn flying_a_drone_puts_a_computer_commander_on_each_team() {
        let args = fly_server_args(Some(&"5960".to_string()), "1");
        assert!(args.windows(2).any(|w| w[0] == "--blue" && w[1] == "computer"), "{args:?}");
        assert!(args.windows(2).any(|w| w[0] == "--red" && w[1] == "computer"), "{args:?}");
        assert!(args.windows(2).any(|w| w[0] == "--seat-port" && w[1] == "5960"), "{args:?}");
        assert!(args.windows(2).any(|w| w[0] == "--speedup" && w[1] == "1"), "{args:?}");
    }

    #[test]
    fn the_cockpit_takes_the_pilots_seat_on_the_apps_server_in_a_window_of_its_own() {
        let args = cockpit_args("blue:2", Some(&"5960".to_string()));
        assert!(args.windows(2).any(|w| w[0] == "--fly" && w[1] == "blue:2"), "{args:?}");
        assert!(args.windows(2).any(|w| w[0] == "--server" && w[1] == "127.0.0.1:5960"), "{args:?}");
        assert!(!args.iter().any(|a| a == "--hidden"), "the cockpit is the pilot's screen: {args:?}");
    }
}

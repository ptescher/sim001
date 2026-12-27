//! Starting ArduPlane SITL: a native build (`ardupilot/build_native.sh`) or the Docker image.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub const DOCKER_IMAGE: &str = "sim001-ardupilot-sitl";
pub const DOCKER_NAME: &str = "sim001-sitl";
/// Where SITL instance 0 listens for a ground station.
pub const MAVLINK_PORT: u16 = 5760;
/// ardupilot/start.sh's default home: the CMAC flying field in Canberra.
pub const HOME: &str = "-35.363261,149.165230,584,353";

/// How SITL is to be started.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    Native {
        program: PathBuf,
        args: Vec<String>,
    },
    Docker {
        args: Vec<String>,
    },
    /// Neither is there: what to do about it.
    Missing(String),
}

/// Where a native build puts ArduPlane under the checkout `root`; in an app bundle it sits
/// beside the programs (`SIM001_BIN`).
pub fn native_binary(root: &Path) -> PathBuf {
    if let Some(bin) = std::env::var_os("SIM001_BIN") {
        let bundled = PathBuf::from(bin).join(if cfg!(windows) { "arduplane.exe" } else { "arduplane" });
        if bundled.exists() {
            return bundled;
        }
    }
    root.join(".ardupilot/build/sitl/bin/arduplane")
}

/// The native ArduPlane with our AGENT mode, for the Towers game server and the runner:
/// `SIM001_BIN` if it has one, else the AGENT build (`AP_DIR=.ardupilot-agent AGENT_EXEC=1
/// ardupilot/build_native.sh`), else the plain build, which flies but has no AGENT mode.
pub fn agent_binary(root: &Path) -> PathBuf {
    agent_binary_from(root, std::env::var_os("SIM001_BIN").as_deref())
}

fn agent_binary_from(root: &Path, sim001_bin: Option<&std::ffi::OsStr>) -> PathBuf {
    let name = if cfg!(windows) { "arduplane.exe" } else { "arduplane" };
    let bundled = sim001_bin.map(|b| PathBuf::from(b).join(name));
    let agent = root.join(".ardupilot-agent/build/sitl/bin").join(name);
    [bundled, Some(agent)].into_iter().flatten().find(|p| p.exists()).unwrap_or_else(|| native_binary(root))
}

/// The command line of a native ArduPlane for the plane `aircraft`: instance 0, at the default
/// home, in real time.
pub fn native_args(root: &Path, aircraft: &str) -> Vec<String> {
    native_instance_args(root, aircraft, 0, HOME, 1.0)
}

/// The same for instance `n`, at `home` ("lat,lon,alt,heading"), `speedup` times real time. Its
/// physics comes from UDP 9002 + 10·n, its MAVLink goes to TCP 5760 + 10·n, and it never waits
/// for a ground station.
pub fn native_instance_args(root: &Path, aircraft: &str, n: u16, home: &str, speedup: f32) -> Vec<String> {
    let parm = |name: &str| root.join("ardupilot").join(name).display().to_string();
    let mut defaults =
        vec![root.join(".ardupilot/Tools/autotest/models/plane.parm").display().to_string(), parm("t1s.parm")];
    if root.join("ardupilot").join(format!("{aircraft}.parm")).exists() {
        defaults.push(parm(&format!("{aircraft}.parm")));
    }
    vec![
        "--model".into(),
        "JSON:127.0.0.1".into(),
        "--speedup".into(),
        format!("{speedup}"),
        "--home".into(),
        home.into(),
        "--defaults".into(),
        defaults.join(","),
        "--serial0".into(),
        "tcp:0".into(),
        format!("-I{n}"),
    ]
}

/// A `pkill -f` pattern for a leftover native ArduPlane of instance `n` started from the checkout
/// `root` (its `--defaults` name files under `root`): another checkout's planes are not matched.
pub fn stale_pattern(root: &Path, n: usize) -> String {
    let mut esc = String::new();
    for c in root.display().to_string().chars() {
        if !c.is_ascii_alphanumeric() && !matches!(c, '/' | '_' | '-') {
            esc.push('\\');
        }
        esc.push(c);
    }
    format!("arduplane --model JSON:.* --defaults {esc}/.ardupilot/.* -I{n}$")
}

/// Stops a native ArduPlane of instance `n` that an earlier run of the checkout `root` left behind. With
/// SIGKILL: on a SIGTERM ArduPlane only sets a flag for its main loop, which it never gets back to
/// while it waits for the physics of a sim that is gone.
pub fn stop_leftover(root: &Path, n: usize) {
    let _ = Command::new("pkill")
        .args(["-KILL", "-f", &stale_pattern(root, n)])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// The `docker run` arguments of the station's image for `aircraft`.
pub fn docker_args(aircraft: &str) -> Vec<String> {
    let a = |s: &str| s.to_string();
    vec![
        a("run"),
        a("--rm"),
        a("--name"),
        a(DOCKER_NAME),
        a("-p"),
        format!("{MAVLINK_PORT}:{MAVLINK_PORT}"),
        a("-e"),
        format!("AIRCRAFT={aircraft}"),
        a("-e"),
        a("NOWAIT=1"),
        a(DOCKER_IMAGE),
    ]
}

/// Native first, then Docker, else say how to get one.
pub fn plan(root: &Path, aircraft: &str, native: bool, docker_image: bool) -> Plan {
    if native {
        Plan::Native { program: native_binary(root), args: native_args(root, aircraft) }
    } else if docker_image {
        Plan::Docker { args: docker_args(aircraft) }
    } else {
        Plan::Missing("this plane has a flight controller, and ArduPilot flies it. Build ArduPilot once with `ardupilot/build_native.sh` (or `docker build -t sim001-ardupilot-sitl ardupilot/`), or start the whole station with `cd domains/teleoperation/console && cargo run --release -- --station`".into())
    }
}

/// Whether the Docker image of the station is built.
pub fn docker_image_exists() -> bool {
    Command::new("docker")
        .args(["image", "inspect", DOCKER_IMAGE])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Where what ArduPlane prints goes: in the directory it runs in.
pub fn log_path(dir: &Path) -> PathBuf {
    dir.join("arduplane.log")
}

/// Starts what the plan says, with `dir` as its working directory (SITL keeps its files there).
/// Returns the child and whether it is a Docker one.
pub fn spawn(dir: &Path, plan: Plan) -> Result<(Child, bool), String> {
    let _ = std::fs::create_dir_all(dir);
    let (mut cmd, docker) = match plan {
        Plan::Native { program, args } => {
            let mut c = Command::new(program);
            c.args(args).current_dir(dir);
            (c, false)
        }
        Plan::Docker { args } => {
            let _ = Command::new("docker")
                .args(["rm", "-f", DOCKER_NAME])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let mut c = Command::new("docker");
            c.args(args);
            (c, true)
        }
        Plan::Missing(why) => return Err(why),
    };
    // What it prints is kept, after a line that says when this start was (a restart adds to the file).
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path(dir))
        .map_err(|e| format!("cannot open {}: {e}", log_path(dir).display()))?;
    {
        use std::io::Write;
        let _ = writeln!(
            &log,
            "--- started {} ---",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
        );
    }
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(err))
        .spawn()
        .map_err(|e| format!("cannot start ArduPilot: {e}"))?;
    Ok((child, docker))
}

/// Native ArduPlane instances (SITL `-I`), each in its own working directory under `dir`, stopped when
/// this is dropped: the planes of a headless game.
pub struct Fleet {
    children: Vec<Child>,
}

impl Fleet {
    pub fn start(
        root: &Path,
        dir: &Path,
        aircraft: &str,
        instances: std::ops::Range<u16>,
        home: &str,
        speedup: f32,
    ) -> Result<Fleet, String> {
        let program = native_binary(root);
        if !program.exists() {
            return Err(format!("no native ArduPlane at {}: run ardupilot/build_native.sh", program.display()));
        }
        let mut fleet = Fleet { children: vec![] };
        for i in instances {
            let plan =
                Plan::Native { program: program.clone(), args: native_instance_args(root, aircraft, i, home, speedup) };
            fleet.children.push(spawn(&dir.join(format!("instance{i}")), plan)?.0);
        }
        Ok(fleet)
    }

    pub fn stop(&mut self) {
        for c in &mut self.children {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.children.clear();
    }
}

impl Drop for Fleet {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The name of an ArduPlane flight mode by its MAVLink custom mode number.
pub fn plane_mode_name(n: u32) -> String {
    match n {
        0 => "MANUAL",
        1 => "CIRCLE",
        2 => "STABILIZE",
        3 => "TRAINING",
        4 => "ACRO",
        5 => "FBWA",
        6 => "FBWB",
        7 => "CRUISE",
        8 => "AUTOTUNE",
        10 => "AUTO",
        11 => "RTL",
        12 => "LOITER",
        13 => "TAKEOFF",
        15 => "GUIDED",
        17 => "QSTABILIZE",
        18 => "QHOVER",
        19 => "QLOITER",
        20 => "QLAND",
        21 => "QRTL",
        AGENT_MODE => "AGENT",
        _ => return format!("MODE {n}"),
    }
    .into()
}

/// The custom mode number of the AGENT mode in the fork (`ardupilot/patches`).
pub const AGENT_MODE: u32 = 50;

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
    }

    /// The game server and the runner need ArduPlane's AGENT mode: SIM001_BIN if it has an
    /// ArduPlane, else the AGENT build (.ardupilot-agent), else the plain one (.ardupilot), which
    /// flies but has no AGENT mode.
    #[test]
    fn the_agent_build_is_found_before_the_plain_one() {
        let dir = std::env::temp_dir().join(format!("sim001-agent-binary-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let make = |sub: &str| {
            let bin = dir.join(sub).join("build/sitl/bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("arduplane"), "").unwrap();
            bin
        };
        assert_eq!(agent_binary_from(&dir, None), dir.join(".ardupilot/build/sitl/bin/arduplane"), "none built");
        make(".ardupilot");
        assert_eq!(agent_binary_from(&dir, None), dir.join(".ardupilot/build/sitl/bin/arduplane"));
        let agent = make(".ardupilot-agent");
        assert_eq!(agent_binary_from(&dir, None), agent.join("arduplane"));
        let other = make("elsewhere");
        assert_eq!(agent_binary_from(&dir, Some(other.as_os_str())), other.join("arduplane"));
        let empty = dir.join("empty");
        assert_eq!(
            agent_binary_from(&dir, Some(empty.as_os_str())),
            agent.join("arduplane"),
            "SIM001_BIN with no ArduPlane"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_native_build_is_preferred_over_docker() {
        assert!(matches!(plan(&root(), "t1s-vtol", true, true), Plan::Native { .. }));
        assert!(matches!(plan(&root(), "t1s-vtol", false, true), Plan::Docker { .. }));
    }

    #[test]
    fn with_neither_it_says_how_to_get_one() {
        let Plan::Missing(why) = plan(&root(), "t1s-vtol", false, false) else { panic!("expected Missing") };
        assert!(why.contains("ardupilot/build_native.sh") && why.contains("--station"), "{why}");
    }

    #[test]
    fn native_sitl_gets_its_physics_from_the_sim_on_this_machine() {
        let args = native_args(&root(), "t1s-vtol").join(" ");
        assert!(args.contains("--model JSON:127.0.0.1"), "{args}");
        assert!(
            args.contains("t1s.parm") && args.contains("t1s-vtol.parm"),
            "the VTOL's parameters go over the T1-S defaults: {args}"
        );
        assert!(
            args.contains("-I0") && args.contains("--serial0 tcp:0"),
            "it does not wait for a ground station: {args}"
        );
    }

    #[test]
    fn instances_take_their_number_and_speed() {
        let args = native_instance_args(&root(), "t1s-vtol", 2, "1,2,3,4", 5.0).join(" ");
        assert!(args.contains("-I2") && args.contains("--speedup 5") && args.contains("--home 1,2,3,4"), "{args}");
    }

    #[test]
    fn docker_gets_the_plane_and_does_not_wait() {
        let args = docker_args("t1s-vtol").join(" ");
        assert!(
            args.contains("AIRCRAFT=t1s-vtol") && args.contains("NOWAIT=1") && args.contains("5760:5760"),
            "{args}"
        );
    }

    /// What ArduPlane prints goes to a file where it runs, so that the console and the launcher
    /// have its side of what happened: the planes of a run are not silent.
    #[test]
    fn what_the_autopilot_prints_is_kept_in_its_directory() {
        let dir = std::env::temp_dir().join(format!("sim001-sitl-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let plan = Plan::Native { program: "echo".into(), args: vec!["ArduPlane V4.6 starting".into()] };
        let (mut child, _) = spawn(&dir, plan).unwrap();
        child.wait().unwrap();
        let text = std::fs::read_to_string(log_path(&dir)).unwrap();
        assert!(text.contains("ArduPlane V4.6 starting"), "{text}");
        assert_eq!(log_path(&dir).file_name().unwrap(), "arduplane.log");
        // The next start adds to it, after a line that says it began.
        let plan = Plan::Native { program: "echo".into(), args: vec!["second".into()] };
        spawn(&dir, plan).unwrap().0.wait().unwrap();
        let text = std::fs::read_to_string(log_path(&dir)).unwrap();
        assert!(text.contains("starting") && text.contains("second") && text.contains("--- started "), "{text}");
    }

    #[test]
    fn the_modes_are_named() {
        assert_eq!(plane_mode_name(18), "QHOVER");
        assert_eq!(plane_mode_name(5), "FBWA");
        assert_eq!(plane_mode_name(21), "QRTL");
        assert_eq!(plane_mode_name(AGENT_MODE), "AGENT");
        assert_eq!(plane_mode_name(99), "MODE 99");
    }

    /// A leftover ArduPlane is looked for by the checkout it came from: another checkout's (or
    /// worktree's) plane of the same instance number is not ours to stop.
    #[test]
    fn leftovers_are_matched_by_checkout_and_instance() {
        let pat = stale_pattern(Path::new("/work/a.b"), 2);
        assert!(pat.contains(r"/work/a\.b/.ardupilot/") && pat.ends_with(" -I2$"), "{pat}");
        assert_ne!(pat, stale_pattern(Path::new("/work/other"), 2));
        // What native_instance_args starts is what the pattern finds.
        let line =
            format!("arduplane {}", native_instance_args(Path::new("/work/a.b"), "t1s-vtol", 2, HOME, 1.0).join(" "));
        let re_ok = line.contains("/work/a.b/.ardupilot/") && line.ends_with("-I2");
        assert!(re_ok, "{line}");
    }

    /// These wait on the clock, on a connection or on a program: CI leaves them out (`--skip real_time::`).
    mod real_time {
        use super::*;

        /// An ArduPlane whose sim is gone waits for its physics for ever and never acts on a SIGTERM, so
        /// it kept its MAVLink port and the next station's ArduPlane could not start. It is stopped all
        /// the same, and another checkout's is left alone.
        #[cfg(unix)]
        #[test]
        fn a_leftover_that_ignores_sigterm_is_stopped() {
            use std::io::BufRead;
            let dir = std::env::temp_dir().join(format!("sim001-leftover-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let start = |checkout: &str| {
                let root = dir.join(checkout);
                std::fs::create_dir_all(&root).unwrap();
                let program = root.join("arduplane");
                std::fs::write(&program, "trap '' TERM\necho ready\nwhile :; do sleep 0.1; done\n").unwrap();
                let mut child = Command::new("sh")
                    .arg(&program)
                    .args(native_instance_args(&root, "t1s-vtol", 2, HOME, 1.0))
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                let mut line = String::new();
                std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
                assert_eq!(line, "ready\n");
                (root, child)
            };
            let (root, mut ours) = start("ours");
            let (_, mut other) = start("other");

            stop_leftover(&root, 2);

            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            let mut stopped = false;
            while !stopped && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(20));
                stopped = ours.try_wait().unwrap().is_some();
            }
            let other_runs = other.try_wait().unwrap().is_none();
            for c in [&mut ours, &mut other] {
                let _ = c.kill();
                let _ = c.wait();
            }
            let _ = std::fs::remove_dir_all(&dir);
            assert!(stopped, "the leftover still runs");
            assert!(other_runs, "another checkout's ArduPlane was stopped");
        }
    }
}

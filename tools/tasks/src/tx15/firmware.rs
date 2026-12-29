//! The models on the TX15's own firmware: EdgeTX Companion has it as a simulator. Each test puts
//! the repository's files on an SD card (a folder), switches the radio on, moves its switches and
//! sticks, and reads the channels that it sends. They need a Mac with Companion 2.12, so they run
//! only when they are asked for:
//!
//!   cargo test --release -p sim001_tasks firmware -- --ignored
//!
//! `EDGETX_COMPANION` is the app, if it is not in /Applications. With `SIM001_PICTURES=dir` the
//! screens of the radio go there.

use super::install;
use super::tests::{PLANES, edgetx, mixes, model};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

const UP: i32 = -1;
const MIDDLE: i32 = 0;
const DOWN: i32 = 1;
/// The radio's switches, in the order of the firmware. The six buttons come next.
const SWITCHES: [&str; 6] = ["SA", "SB", "SC", "SD", "SE", "SF"];
/// The firmware's sticks, in the order of the channels: aileron, elevator, throttle, rudder.
const STICKS: [usize; 4] = [3, 2, 1, 0];
const THROTTLE: usize = 1;
/// The knob S1: EdgeTX's files call it P1.
const S1: usize = 4;

/// Long enough for a busy computer. What a test waits for comes much sooner.
const PATIENCE: Duration = Duration::from_secs(20);

fn run(command: &mut Command) {
    let out = command.output().unwrap_or_else(|e| panic!("{command:?}: {e}"));
    assert!(out.status.success(), "{command:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn companion() -> PathBuf {
    if let Some(app) = std::env::var_os("EDGETX_COMPANION") {
        return app.into();
    }
    let apps = fs::read_dir("/Applications").expect("/Applications").flatten().map(|e| e.path());
    apps.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("EdgeTX Companion")))
        .max()
        .expect("EdgeTX Companion is not in /Applications: get it from edgetx.org, or set EDGETX_COMPANION")
}

fn temp() -> PathBuf {
    std::env::temp_dir().join(format!("tx15-firmware-{}", std::process::id()))
}

/// A copy of Companion's TX15 that finds the app's libraries from outside of the app.
static LIBRARY: LazyLock<PathBuf> = LazyLock::new(|| {
    let app = companion().join("Contents");
    fs::create_dir_all(temp()).unwrap();
    let copy = temp().join("library");
    let ours = app.join("Resources/libedgetx-tx15-simulator.dylib");
    fs::copy(&ours, &copy).unwrap_or_else(|e| panic!("{}: {e}", ours.display()));
    run(Command::new("install_name_tool").arg("-add_rpath").arg(app.join("Frameworks")).arg(&copy));
    run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&copy));
    // (One stays, whatever the number of runs. A rename leaves another run the one that it has open.)
    let library = std::env::temp_dir().join("tx15-firmware.dylib");
    fs::rename(&copy, &library).unwrap();
    library
});

struct Radio {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
    card: PathBuf,
}

impl Radio {
    /// A radio that is off, with the repository's files on its card and this aircraft's model chosen.
    fn new(test: &str, id: &str) -> Self {
        let card = temp().join(format!("{test}-{id}"));
        let _ = fs::remove_dir_all(&card);
        fs::create_dir_all(card.join("MODELS")).unwrap();
        fs::create_dir_all(card.join("RADIO")).unwrap();
        fs::write(card.join("RADIO/radio.yml"), "").unwrap();
        install(&edgetx(), &card, &[], &[]).unwrap();
        let ours = model(id);
        let file = super::models(&card.join("MODELS")).unwrap().into_iter().find(|(_, text)| *text == ours);
        let file = file.expect("the model is on the card").0;
        // (Stick mode 1 is the pilots' mode 2. `manuallyEdited` leaves out the checksum.)
        let radio = format!(
            "semver: 2.12.4\nboard: tx15\nmanuallyEdited: 1\nstickMode: 1\ncurrModelFilename: \"{}\"\n",
            file.file_name().unwrap().to_string_lossy()
        );
        fs::write(card.join("RADIO/radio.yml"), radio).unwrap();

        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tx15/firmware.py");
        let mut child = Command::new("arch")
            .args(["-x86_64", "/usr/bin/python3"])
            .args([&script, &*LIBRARY, &card])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("arch");
        let (to, from) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        let mut radio = Self { child, to, from, card };
        radio.stick(THROTTLE, -1024);
        radio
    }

    /// The same, switched on without the warnings of the start.
    fn on(test: &str, id: &str) -> Self {
        let mut radio = Self::new(test, id);
        radio.say("start quiet");
        radio
    }

    fn say(&mut self, command: &str) -> String {
        writeln!(self.to, "{command}").expect("the firmware runs");
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        assert!(!line.is_empty(), "the firmware stopped at: {command}");
        line.trim_end().to_string()
    }

    fn switch(&mut self, name: &str, position: i32) {
        let i = SWITCHES.iter().position(|s| *s == name).expect("a switch");
        self.say(&format!("switch {i} {position}"));
    }

    /// Presses one of the six buttons on the front, from 1, and lets it go.
    fn press(&mut self, button: usize) {
        for position in [DOWN, UP] {
            self.say(&format!("switch {} {position}", SWITCHES.len() + button - 1));
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    fn stick(&mut self, i: usize, value: i32) {
        self.say(&format!("stick {i} {value}"));
    }

    fn channel(&mut self, channel: usize) -> u16 {
        self.say("channels").split(' ').nth(channel - 1).unwrap().parse().unwrap()
    }

    /// Waits for a channel (from 1) to be there.
    fn sends(&mut self, channel: usize, want: u16, why: &str) {
        let start = Instant::now();
        loop {
            let got = self.channel(channel);
            if got.abs_diff(want) <= 2 {
                return;
            }
            assert!(start.elapsed() < PATIENCE, "{why}: CH{channel} is {got}, not {want}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits for the first screen, and says whether it is a warning (they are red at the top) or the
    /// model's (its top bar is blue).
    fn warns(&mut self) -> bool {
        let start = Instant::now();
        loop {
            let rgb = self.say("screen 240 20");
            let rgb: Vec<u16> = rgb.split(' ').map(|c| c.parse().unwrap()).collect();
            match rgb[..] {
                [r, g, b] if r > 180 && g < 60 && b < 60 => return true,
                [r, _, b] if b > 100 && r < 60 => return false,
                _ => {}
            }
            assert!(start.elapsed() < PATIENCE, "no screen that I know: {rgb:?} at the top");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn picture(&mut self, name: &str) {
        if let Some(dir) = std::env::var_os("SIM001_PICTURES") {
            let raw = self.card.join("picture");
            self.say(&format!("picture {}", raw.display()));
            let (rgb, png) = (fs::read(raw).unwrap(), Path::new(&dir).join(format!("{name}.png")));
            image::save_buffer(png, &rgb, 480, 320, image::ColorType::Rgb8).unwrap();
        }
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.card);
        // (It goes only when it is empty: after the last radio.)
        let _ = fs::remove_dir(temp());
    }
}

fn aircraft() -> impl Iterator<Item = &'static str> {
    simulation_aircraft::AIRCRAFT.iter().map(|a| a.id)
}

/// The switch that arms: the source of channel 5.
fn arm_switch(id: &str) -> String {
    mixes(&model(id), 5)[0].0.clone()
}

/// Every stick has its channel, in Betaflight's and ArduPilot's order, with all of its travel.
#[test]
#[ignore = "needs a Mac with EdgeTX Companion"]
fn the_sticks_go_all_the_way_on_channels_1_to_4() {
    for id in aircraft() {
        let mut radio = Radio::on("sticks", id);
        // (On the whoop, S1 all the way up leaves the throttle all of its travel.)
        radio.stick(S1, 1024);
        for (i, stick) in STICKS.into_iter().enumerate() {
            for (value, us) in [(-1024, 1000), (0, 1500), (1024, 2000)] {
                radio.stick(stick, value);
                radio.sends(i + 1, us, id);
            }
        }
    }
}

#[test]
#[ignore = "needs a Mac with EdgeTX Companion"]
fn the_arm_switch_is_channel_5() {
    for id in aircraft() {
        let mut radio = Radio::on("arm", id);
        let switch = arm_switch(id);
        for (position, us) in [(UP, 1000), (DOWN, 2000), (UP, 1000)] {
            radio.switch(&switch, position);
            radio.sends(5, us, id);
        }
    }
}

/// SB goes through ANGLE, HORIZON and ACRO, and the whoop's other switches leave the mode alone.
#[test]
#[ignore = "needs a Mac with EdgeTX Companion"]
fn sb_is_the_mode_of_the_whoop() {
    let mut radio = Radio::on("mode", "air65");
    for (position, us, mode) in [(UP, 1000, "angle"), (MIDDLE, 1500, "horizon"), (DOWN, 2000, "acro")] {
        radio.switch("SB", position);
        radio.sends(6, us, mode);
        for (switch, channel) in [("SA", 5), ("SC", 7), ("SD", 8)] {
            radio.switch(switch, DOWN);
            radio.sends(channel, 2000, switch);
            assert_eq!(radio.channel(6), us, "{switch} moved the mode");
            radio.switch(switch, UP);
            radio.sends(channel, 1000, switch);
        }
        std::thread::sleep(Duration::from_millis(500));
        radio.picture(&format!("air65-{mode}"));
    }
}

/// S1 limits the whoop's throttle, from half of it to all of it. The closed throttle stays closed, or
/// the whoop would not arm, and the other sticks keep all of their travel.
#[test]
#[ignore = "needs a Mac with EdgeTX Companion"]
fn s1_limits_the_throttle_of_the_whoop() {
    let mut radio = Radio::on("limit", "air65");
    for (knob, half, full) in [(-1024, 1250, 1500), (0, 1375, 1750), (1024, 1500, 2000)] {
        radio.stick(S1, knob);
        for (stick, us) in [(-1024, 1000), (0, half), (1024, full)] {
            radio.stick(THROTTLE, stick);
            radio.sends(3, us, &format!("S1 at {knob}, the throttle at {stick}"));
        }
        for (i, stick) in STICKS.into_iter().enumerate().filter(|(_, stick)| *stick != THROTTLE) {
            for (value, us) in [(-1024, 1000), (1024, 2000), (0, 1500)] {
                radio.stick(stick, value);
                radio.sends(i + 1, us, &format!("S1 at {knob}"));
            }
        }
    }
}

/// Each of the six buttons puts channel 8 in its own of ArduPilot's six ranges.
#[test]
#[ignore = "needs a Mac with EdgeTX Companion"]
fn the_buttons_are_the_modes_of_the_planes() {
    for (id, _) in PLANES {
        let mut radio = Radio::on("buttons", id);
        // (Not in order, and the first one last: the radio starts on it.)
        for button in [4, 2, 6, 3, 5, 1] {
            let want = mixes(&model(id), 8)[button - 1].1;
            radio.press(button);
            radio.sends(8, (1500.0 + want as f32 * 5.0).round() as u16, &format!("{id}, button {button}"));
            assert_eq!(simulation_aircraft::rc_mode_slot(radio.channel(8)), button - 1, "{id}");
        }
    }
}

/// The radio warns at the start when the throttle is open or the arm switch is on, and not when all
/// is as it should be.
#[test]
#[ignore = "needs a Mac with EdgeTX Companion"]
fn the_radio_warns_before_it_starts_armed() {
    for id in aircraft() {
        let warns = |set: &dyn Fn(&mut Radio)| {
            let mut radio = Radio::new("start", id);
            set(&mut radio);
            radio.say("start warn");
            radio.warns()
        };
        assert!(!warns(&|_| ()), "{id}: all up, and the throttle closed");
        assert!(warns(&|r| r.switch(&arm_switch(id), DOWN)), "{id}: armed");
        assert!(warns(&|r| r.stick(THROTTLE, 0)), "{id}: the throttle is open");
    }
}

/// The whoop does not start in ACRO without a warning.
#[test]
#[ignore = "needs a Mac with EdgeTX Companion"]
fn the_radio_warns_when_the_whoop_is_not_in_angle() {
    for position in [MIDDLE, DOWN] {
        let mut radio = Radio::new("start-mode", "air65");
        radio.switch("SB", position);
        radio.say("start warn");
        assert!(radio.warns(), "SB at {position}");
        radio.picture("air65-warning");
    }
}

/// Our widgets load on the radio's own Lua.
#[test]
#[ignore = "needs a Mac with EdgeTX Companion"]
fn the_widgets_load() {
    for id in aircraft() {
        let mut radio = Radio::on("widgets", id);
        assert!(!radio.warns());
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(radio.say("errors"), "", "{id}");
        radio.picture(id);
    }
}

//! The real Betaflight for the whoop: its simulator build (SITL, betaflight/build_native.sh), which
//! the sim starts for itself. Without that build the whoop flies on the sim's own small Betaflight
//! (see `betaflight`).
//!
//! Betaflight runs on its own clock, so the physics run in real time on a thread here. Each step
//! sends it the gyro, the accelerometer and the radio's channels over UDP, and takes the newest
//! motor outputs. What it is doing (armed or not, the mode, why it does not arm) comes over MSP, the
//! protocol of Betaflight Configurator, on UART4, and what it draws in the goggles (see `osd`) on
//! UART5. UART1 is free for Configurator.

use crate::betaflight;
use crate::osd::Osd;
use crate::sim::{FlightMode, SimCore};
use bevy::math::{Mat3, Quat, Vec3};
use simulation_physics::FlightState;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The physics step (s).
const DT: f32 = 0.001;
/// Every how many steps the radio's channels go (ExpressLRS at 250 Hz).
const RC_STEPS: u32 = 4;
/// After a stall longer than this the time that was missed is let go.
const MOST_BEHIND: Duration = Duration::from_millis(50);
/// After this long without motor outputs Betaflight has stopped.
const SILENT: Duration = Duration::from_millis(200);
/// The settings of the quadcopter called `name` (in `root`), then the pilot's own (in the `data`
/// folder): what Betaflight Configurator's CLI prints for `diff all`.
pub fn settings_of(name: &str, root: &Path, data: &Path) -> String {
    let base = std::fs::read_to_string(root.join(format!("betaflight/{name}.txt"))).unwrap_or_default();
    let pilot = std::fs::read_to_string(data.join(format!("betaflight-{name}.txt"))).ok();
    settings(&base, pilot.as_deref())
}

/// Where the Betaflight of the quadcopter called `name` keeps what it saves.
pub fn folder(name: &str, data: &Path) -> PathBuf {
    data.join(if name == "air65" { "logs/betaflight".into() } else { format!("logs/betaflight-{name}") })
}

const LOG: &str = "betaflight.log";

/// What Betaflight says of itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub armed: bool,
    pub mode: FlightMode,
    /// Its arming disable flags.
    pub refuses: u32,
}

/// The whoop's link to Betaflight, in the sim's core.
#[derive(Debug, Default)]
pub struct Link {
    /// The last report, and when it came.
    report: Option<(Instant, Report)>,
    /// The mode that the pilot's switch or key asks for.
    pub wanted: Option<FlightMode>,
    /// After a reset the arm switch counts as off until it has been off.
    pub blocked: bool,
    /// The radio's own channels 5 to 8 while a radio flies.
    pub aux: Option<visualization_pads::input::AuxChannels>,
    /// The TCP port for Betaflight Configurator.
    pub configurator: u16,
    /// What Betaflight draws in the goggles.
    pub osd: Option<Osd>,
}

impl Link {
    pub fn report(&self) -> Option<Report> {
        self.report.filter(|(at, _)| at.elapsed() < Duration::from_secs(1)).map(|(_, r)| r)
    }
}

/// The build that `betaflight/build_native.sh` makes, or the app's own beside the sim.
pub fn binary(root: &Path) -> PathBuf {
    let bundled = std::env::current_exe().ok().map(|exe| exe.with_file_name("betaflight_SITL")).filter(|b| b.exists());
    bundled.unwrap_or_else(|| root.join(".betaflight/obj/betaflight_SITL"))
}

/// The settings for a run: the whoop's switches, then the pilot's own. Of those, only what a
/// simulated board has: a real board's pins, ports and identity stay out.
pub fn settings(base: &str, pilot: Option<&str>) -> String {
    const KEEP: [&str; 9] =
        ["aux", "adjrange", "feature", "set", "profile", "rateprofile", "simplified_tuning", "map", "rxrange"];
    // The sim's own way in, and the hardware that is not there.
    const NOT: [&str; 17] = [
        "_uart",
        "_hardware",
        "motor_pwm_protocol",
        "dshot",
        "_bus",
        "_spi",
        "_i2c",
        "align",
        "calibration",
        "serialrx",
        "vbat",
        "battery_meter",
        "current_meter",
        "force_battery",
        "osd_displayport",
        "blackbox",
        // Which way the props turn is the simulated airframe's.
        "yaw_motors_reversed",
    ];
    let mut out = String::from(base);
    for line in pilot.unwrap_or_default().lines().map(str::trim) {
        let mut words = line.split_whitespace();
        let (first, second) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        // (`osd_vbat_pos` is a place on the goggles, and no hardware.)
        let place = second.starts_with("osd_") && second.ends_with("_pos");
        let hardware = first == "set" && !place && NOT.iter().any(|n| second.contains(n));
        let feature = first == "feature" && !["AIRMODE", "-AIRMODE", "ANTI_GRAVITY", "-ANTI_GRAVITY"].contains(&second);
        if KEEP.contains(&first) && !hardware && !feature {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str("save\n");
    out
}

/// The gyro, the accelerometer and the attitude as Betaflight's Gazebo bridge sends them. The body
/// is front, right, down there, and right, up, back here.
fn state_packet(s: &FlightState, time: f64, still: bool) -> Vec<u8> {
    let frd = |v: Vec3| [-v.z, v.x, -v.y].map(f64::from);
    let omega = if still { Vec3::ZERO } else { s.omega };
    let force = if still { s.rot.inverse() * Vec3::Y * 9.80665 } else { s.specific_force };
    // From the body (front, left, up) to the world (east, north, up).
    let body = Mat3::from_cols(-Vec3::Z, -Vec3::X, Vec3::Y);
    let world = Mat3::from_cols(Vec3::X, -Vec3::Z, Vec3::Y).transpose();
    let q = Quat::from_mat3(&(world * Mat3::from_quat(s.rot) * body));
    let quat = [q.w, q.x, -q.y, -q.z].map(f64::from);
    let velocity = [s.vel.x, -s.vel.z, s.vel.y].map(f64::from);
    // No such place: Betaflight takes it as no GPS.
    let position = [999.0, 999.0, s.pos.y as f64];
    std::iter::once(time)
        .chain(frd(omega))
        .chain(frd(force))
        .chain(quat)
        .chain(velocity)
        .chain(position)
        .chain([101_325.0])
        // (A Betaflight without patch 0005 reads up to here.)
        .chain([s.voltage, s.current, s.used_mah].map(f64::from))
        .flat_map(f64::to_le_bytes)
        .collect()
}

fn channels_packet(channels: &[u16; 16], time: f64) -> Vec<u8> {
    time.to_le_bytes().into_iter().chain(channels.iter().flat_map(|c| c.to_le_bytes())).collect()
}

/// The motor outputs, 0 to 1. Turning backwards (turtle mode) they are negative: see
/// `betaflight/patches/0004-sitl-turtle-mode.patch`.
fn motors(packet: &[u8]) -> Option<[f32; 4]> {
    let at = |i: usize| f32::from_le_bytes(packet[4 * i..4 * i + 4].try_into().unwrap());
    (packet.len() == 16).then(|| std::array::from_fn(|i| at(i).clamp(-1.0, 1.0)))
}

/// MSP, version 1.
mod msp {
    pub const STATUS: u8 = 101;
    pub const BOX_IDS: u8 = 119;
    pub const DISPLAYPORT: u8 = 182;

    pub fn request(command: u8) -> [u8; 6] {
        [b'$', b'M', b'<', 0, command, command]
    }

    /// The next whole answer in `buf`: its command and payload.
    pub fn take(buf: &mut Vec<u8>) -> Option<(u8, Vec<u8>)> {
        loop {
            let start = buf.windows(3).position(|w| w == b"$M>")?;
            buf.drain(..start);
            let end = 6 + *buf.get(3)? as usize;
            if buf.len() < end {
                return None;
            }
            let frame: Vec<u8> = buf.drain(..end).collect();
            if frame[3..end - 1].iter().fold(0, |a, b| a ^ b) == frame[end - 1] {
                return Some((frame[4], frame[5..end - 1].to_vec()));
            }
        }
    }
}

/// Reads a status: `boxes` are the ids of the modes, in the order of the status's bits.
fn read_status(p: &[u8], boxes: &[u8]) -> Option<Report> {
    const ARM: u8 = 0;
    const ANGLE: u8 = 1;
    const HORIZON: u8 = 2;
    let more = *p.get(15)? as usize;
    let flags = p.get(17 + more..21 + more)?;
    let on = |id: u8| {
        boxes.iter().position(|b| *b == id).is_some_and(|i| {
            let byte = if i < 32 { 6 + i / 8 } else { 16 + (i - 32) / 8 };
            p.get(byte).is_some_and(|b| b & (1 << (i % 8)) != 0)
        })
    };
    let mode = if on(ANGLE) {
        FlightMode::Angle
    } else if on(HORIZON) {
        FlightMode::Horizon
    } else {
        FlightMode::Acro
    };
    Some(Report { armed: on(ARM), mode, refuses: u32::from_le_bytes(flags.try_into().unwrap()) })
}

/// Some of its reasons not to arm: the throttle is open, it is not level, turtle mode has just gone
/// off, and the arm switch has to go off first.
pub const THROTTLE: u32 = 1 << 7;
pub const NOT_LEVEL: u32 = 1 << 8;
pub const TURTLE: u32 = 1 << 25;
pub const SWITCH: u32 = 1 << 29;

/// Why Betaflight does not arm, in the pilot's words, from its flags.
pub fn refusal(flags: u32, radio: bool) -> Option<&'static str> {
    // Refused once, it wants the switch off first, whatever the reason was.
    if flags == SWITCH && !radio {
        return Some("Press B twice to arm");
    }
    const WHY: [(u32, &str); 10] = [
        (THROTTLE, "Close the throttle to arm"),
        (SWITCH, "Move the arm switch (CH5) off, and on again"),
        (NOT_LEVEL, "It is not level"),
        (TURTLE, "Turtle mode was on: move the arm switch off, and on again"),
        (1 << 2, "Betaflight has no radio signal"),
        (1 << 9, "Betaflight is starting"),
        (1 << 12, "Betaflight is calibrating the gyro"),
        (1 << 13, "Betaflight Configurator's CLI is open"),
        (1 << 16, "Betaflight Configurator stops it from arming"),
        (1 << 5, "Runaway takeoff: move the arm switch off, and on again"),
    ];
    WHY.iter().find(|(bit, _)| flags & bit != 0).map(|(_, why)| *why).or((flags != 0).then_some("Betaflight refuses"))
}

/// The ports of one Betaflight: the first of its four UDP ports, and the one before its UART1.
#[derive(Clone, Copy, Debug)]
struct Ports {
    udp: u16,
    tcp: u16,
}

impl Ports {
    /// The first that nobody uses. Configurator looks at 5761 first, so that comes first.
    fn free() -> Option<Ports> {
        (0..20).map(|i| Ports { udp: 9101 + 10 * i, tcp: 5760 + 40 * i }).find(|p| {
            (0..4).all(|n| UdpSocket::bind(("0.0.0.0", p.udp + n)).is_ok())
                && [1, 4, 5].iter().all(|n| TcpListener::bind(("0.0.0.0", p.tcp + n)).is_ok())
        })
    }
}

/// Betaflight's process. It ends when this is dropped.
struct Process {
    child: Child,
    binary: PathBuf,
    dir: PathBuf,
    ports: Ports,
}

impl Process {
    fn start(binary: &Path, dir: &Path, ports: Ports) -> std::io::Result<Self> {
        let log = std::fs::File::create(dir.join(LOG))?;
        let child = Command::new(binary)
            .args(["--udp-port", &ports.udp.to_string(), "--tcp-port", &ports.tcp.to_string(), "--exit-with-parent"])
            .current_dir(dir)
            .stderr(log.try_clone()?)
            .stdout(log)
            .spawn()?;
        Ok(Self { child, binary: binary.into(), dir: dir.into(), ports })
    }

    /// Starts it again if it has ended, as Configurator's "Save and Reboot" makes it do.
    fn keep_up(&mut self) {
        if let Ok(Some(_)) = self.child.try_wait()
            && let Ok(again) = Self::start(&self.binary, &self.dir, self.ports)
        {
            *self = again;
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A Betaflight that was started, for [`fly`].
pub struct Running {
    process: Process,
    motors: UdpSocket,
    osd: Osd,
}

/// The one that flies, kept until the sim stops.
static KEPT: Mutex<Option<Process>> = Mutex::new(None);

pub fn stop() {
    KEPT.lock().unwrap().take();
}

/// Starts Betaflight in `dir`, where it keeps its settings (eeprom.bin). They are written anew when
/// `settings` changes: until then, what the pilot sets with Configurator stays.
pub fn start(binary: &Path, dir: &Path, settings: &str) -> Result<Running, String> {
    let fail = |what: &str, e: std::io::Error| format!("Betaflight: {what}: {e}");
    let binary = binary.canonicalize().map_err(|e| fail("no build", e))?;
    std::fs::create_dir_all(dir).map_err(|e| fail("its folder", e))?;
    let osd = Osd::new(settings);
    // Another build does not know what this one saved, or knows more: it gets the settings again.
    let built = std::fs::metadata(&binary).and_then(|m| Ok((m.len(), m.modified()?)));
    let built = built.map(|(len, at)| (len, at.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()));
    let settings = &format!("# build {built:?}\n{settings}");
    let loaded = dir.join("settings.txt");
    if std::fs::read_to_string(&loaded).ok().as_deref() != Some(settings) || !dir.join("eeprom.bin").exists() {
        let _ = std::fs::remove_file(dir.join("eeprom.bin"));
        std::fs::write(dir.join("loading.txt"), settings).map_err(|e| fail("its settings", e))?;
        let log = std::fs::File::create(dir.join("settings.log")).map_err(|e| fail("its log", e))?;
        let mut child = Command::new(&binary)
            .args(["--config", "loading.txt"])
            .current_dir(dir)
            .stdout(log)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| fail("it does not start", e))?;
        let end = Instant::now() + Duration::from_secs(10);
        let done = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        if !done {
            return Err(format!("Betaflight does not take its settings: see {}", dir.join("settings.log").display()));
        }
        std::fs::rename(dir.join("loading.txt"), &loaded).map_err(|e| fail("its settings", e))?;
    }
    let ports = Ports::free().ok_or("Betaflight: no free ports")?;
    let motors = UdpSocket::bind(("127.0.0.1", ports.udp + 1)).map_err(|e| fail("its port", e))?;
    motors.set_nonblocking(true).map_err(|e| fail("its port", e))?;
    let process = Process::start(&binary, dir, ports).map_err(|e| fail("it does not start", e))?;
    Ok(Running { process, motors, osd })
}

/// Flies the whoop of `core` with it, until the sim stops.
pub fn fly(core: Arc<Mutex<SimCore>>, running: Running) {
    let Running { process, motors, osd } = running;
    let ports = process.ports;
    *KEPT.lock().unwrap() = Some(process);
    core.lock().unwrap().whoop_link = Some(Link { configurator: ports.tcp + 1, osd: Some(osd), ..Default::default() });
    println!("Betaflight flies it. Betaflight Configurator connects to tcp://127.0.0.1:{}", ports.tcp + 1);
    let watched = core.clone();
    std::thread::Builder::new()
        .name("betaflight-msp".into())
        .spawn(move || watch(&watched, ports.tcp + 4))
        .expect("spawn Betaflight's MSP thread");
    let goggles = core.clone();
    std::thread::Builder::new()
        .name("betaflight-osd".into())
        .spawn(move || look(&goggles, ports.tcp + 5))
        .expect("spawn Betaflight's OSD thread");
    std::thread::Builder::new()
        .name("betaflight".into())
        .spawn(move || run(&core, &motors, ports.udp))
        .expect("spawn Betaflight's thread");
}

/// The physics, in real time.
fn run(core: &Mutex<SimCore>, socket: &UdpSocket, udp: u16) {
    let mut out = [0.0; 4];
    let mut buf = [0u8; 256];
    let (mut time, mut count) = (0.0f64, 0u32);
    let mut heard = Instant::now();
    let mut next = Instant::now();
    loop {
        // The newest motor outputs; the older ones are past.
        while let Ok(n) = socket.recv(&mut buf) {
            out = motors(&buf[..n]).unwrap_or(out);
            heard = Instant::now();
        }
        // It has stopped: so do the motors.
        let silent = heard.elapsed() > SILENT;
        if silent {
            out = [0.0; 4];
        }
        let (state, channels) = {
            let mut c = core.lock().unwrap();
            let paused = c.domain.paused;
            if silent {
                c.domain.armed = false;
                c.whoop_link.iter_mut().for_each(|link| link.report = None);
            }
            if !paused {
                c.step_whoop(&out, DT);
            }
            (state_packet(&c.domain.state, time, paused), c.whoop_channels())
        };
        // (Betaflight may not listen yet.)
        let _ = socket.send_to(&state, ("127.0.0.1", udp + 2));
        if count.is_multiple_of(RC_STEPS) {
            let _ = socket.send_to(&channels_packet(&channels, time), ("127.0.0.1", udp + 3));
        }
        time += DT as f64;
        count = count.wrapping_add(1);
        next += Duration::from_secs_f32(DT);
        match next.checked_duration_since(Instant::now()) {
            Some(wait) => std::thread::sleep(wait),
            None if next.elapsed() > MOST_BEHIND => next = Instant::now(),
            None => {}
        }
    }
}

/// Asks Betaflight what it is doing, 20 times a second.
fn watch(core: &Mutex<SimCore>, port: u16) {
    loop {
        if let Some(process) = KEPT.lock().unwrap().as_mut() {
            process.keep_up();
        }
        if let Ok(mut line) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = (line.set_read_timeout(Some(Duration::from_millis(50))), line.set_nodelay(true));
            let (mut heard, mut boxes, mut buf) = (vec![], vec![], [0u8; 512]);
            loop {
                let ask = if boxes.is_empty() { msp::BOX_IDS } else { msp::STATUS };
                if line.write_all(&msp::request(ask)).is_err() {
                    break;
                }
                match line.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => heard.extend_from_slice(&buf[..n]),
                    Err(_) => {}
                }
                while let Some((command, payload)) = msp::take(&mut heard) {
                    match command {
                        msp::BOX_IDS => boxes = payload,
                        msp::STATUS => {
                            if let Some(report) = read_status(&payload, &boxes) {
                                core.lock().unwrap().whoop_reports(report);
                            }
                        }
                        _ => {}
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Takes what Betaflight draws in the goggles. It sends it unasked.
fn look(core: &Mutex<SimCore>, port: u16) {
    loop {
        if let Ok(mut line) = TcpStream::connect(("127.0.0.1", port)) {
            let (mut heard, mut buf) = (vec![], [0u8; 2048]);
            while let Ok(n @ 1..) = line.read(&mut buf) {
                heard.extend_from_slice(&buf[..n]);
                while let Some((command, payload)) = msp::take(&mut heard) {
                    if command == msp::DISPLAYPORT
                        && let Some(osd) = core.lock().unwrap().whoop_link.as_mut().and_then(|l| l.osd.as_mut())
                    {
                        osd.take(&payload);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

impl SimCore {
    /// The radio's channels as Betaflight's receiver gets them: AETR, and the switches.
    pub fn whoop_channels(&self) -> [u16; 16] {
        let link = self.whoop_link.as_ref();
        let mut rc = match self.uart_rc.filter(|rc| betaflight::receive(rc).is_some()) {
            Some(rc) => rc,
            None => {
                let s = &self.domain.sticks;
                let us = |x: f32| (1500.0 + 500.0 * x.clamp(-1.0, 1.0)).round() as u16;
                let mut rc = [1000; 16];
                // CH2 high is the stick forward.
                rc[..4].copy_from_slice(&[us(s.roll), us(-s.pitch), us(2.0 * s.throttle - 1.0), us(s.yaw)]);
                rc[4] = if self.domain.arm_switch { 2000 } else { 1000 };
                rc[5] = match self.wanted_mode() {
                    FlightMode::Angle => 1000,
                    FlightMode::Horizon => 1500,
                    _ => 2000,
                };
                rc[6] = if self.domain.turtle { 2000 } else { 1000 };
                if let Some(aux) = link.and_then(|l| l.aux) {
                    (rc[4], rc[5], rc[6], rc[7]) = (aux.ch5, aux.ch6, aux.ch7, aux.ch8);
                }
                rc
            }
        };
        if link.is_some_and(|l| l.blocked) {
            rc[4] = 1000;
        }
        rc
    }

    /// The mode that the pilot asks for. The whoop's own Betaflight takes it at once.
    pub fn wanted_mode(&self) -> FlightMode {
        self.whoop_link.as_ref().and_then(|l| l.wanted).unwrap_or(self.domain.mode)
    }

    pub fn whoop_reports(&mut self, r: Report) {
        let Some(link) = &mut self.whoop_link else { return };
        link.report = Some((Instant::now(), r));
        // Betaflight looks at the turtle switch as it arms.
        self.domain.flipping = r.armed && self.domain.turtle && (self.domain.flipping || !self.domain.armed);
        (self.domain.armed, self.domain.mode) = (r.armed, r.mode);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// There is one [`KEPT`]: the tests with a real Betaflight take turns.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    #[test]
    fn the_pilots_settings_leave_the_real_boards_hardware_out() {
        let pilot = "batch start\nboard_name BETAFPVG473\ndefaults nosave\nresource MOTOR 1 B01\nfeature -GPS\n\
                     feature AIRMODE\nserial UART4 64 115200 57600 0 115200\nset msp_2_uart = NONE\n\
                     set gyro_1_align = CW90\nset motor_pwm_protocol = DSHOT300\naux 1 1 1 900 1400 0 0\nprofile 0\n\
                     set p_roll = 70\nrateprofile 0\nset roll_srate = 60\nsave";
        let kept = "base\nfeature AIRMODE\naux 1 1 1 900 1400 0 0\nprofile 0\nset p_roll = 70\nrateprofile 0\n\
                    set roll_srate = 60\nsave\n";
        assert_eq!(settings("base\n", Some(pilot)), kept);
        assert_eq!(settings("base\n", None), "base\nsave\n");
        // The goggles show what the pilot put there. Where it is sent is the sim's.
        let goggles = "feature OSD\nset osd_vbat_pos = 2465\nset vcd_video_system = HD\nset vbat_scale = 109\n\
                       set osd_displayport_device = MAX7456\nset osd_uart = NONE";
        let kept = "base\nset osd_vbat_pos = 2465\nset vcd_video_system = HD\nsave\n";
        assert_eq!(settings("base\n", Some(goggles)), kept);
        // Which way the props turn is the simulated airframe's: the other way round it spins.
        assert_eq!(settings("base\n", Some("set yaw_motors_reversed = ON")), "base\nsave\n");
    }

    /// With the keys, B arms after a crash: the switch goes back to off with the whoop. A radio's
    /// switch is where the pilot has it, so it counts only once it has been off.
    #[test]
    fn put_back_the_whoop_waits_for_the_switch() {
        let mut c = SimCore::new((simulation_aircraft::find("air65").unwrap().params)(), vec![], false, 9002);
        c.whoop_link = Some(Link::default());
        c.set_arm_switch(true);
        assert_eq!(c.whoop_channels()[4], 2000);
        c.reset();
        assert_eq!((c.whoop_channels()[4], c.domain.arm_switch), (1000, false));
        c.set_arm_switch(true);
        assert_eq!(c.whoop_channels()[4], 2000, "one press arms it");

        let aux = |ch5| Some(visualization_pads::input::AuxChannels { ch5, ch6: 1500, ch7: 1000, ch8: 1000 });
        c.whoop_link.as_mut().unwrap().aux = aux(1900);
        assert_eq!(c.whoop_channels()[4..6], [1900, 1500], "the radio's own channels");
        c.reset();
        assert_eq!(c.whoop_channels()[4], 1000);
        c.whoop_link.as_mut().unwrap().aux = aux(1000);
        c.set_arm_switch(false);
        c.whoop_link.as_mut().unwrap().aux = aux(1900);
        c.set_arm_switch(true);
        assert_eq!(c.whoop_channels()[4], 1900);
    }

    /// Level at rest Betaflight wants -1 g on its down axis; the turns are about front, right, down.
    #[test]
    fn the_sensors_are_in_betaflights_axes() {
        let mut s = FlightState::new(&(simulation_aircraft::find("air65").unwrap().params)(), &crate::terrain::start());
        (s.rot, s.specific_force, s.omega) = (Quat::IDENTITY, Vec3::Y * 9.8, Vec3::new(1.0, 2.0, 3.0));
        let packet = state_packet(&s, 5.0, false);
        let f: Vec<f64> = packet.chunks(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).collect();
        assert_eq!((packet.len(), f[0]), (168, 5.0));
        assert_eq!(f[18..], [s.voltage, s.current, s.used_mah].map(f64::from), "and the battery");
        assert_eq!(f[1..4], [-3.0, 1.0, -2.0]);
        assert!((f[6] + 9.8).abs() < 1e-5 && f[4].abs() + f[5].abs() < 1e-5);
    }

    #[test]
    fn a_status_says_armed_the_mode_and_why_not() {
        // The bits are in the order of the box ids.
        let mut p = vec![0u8; 21];
        p[6] = 0b101;
        p[17..21].copy_from_slice(&(1u32 << 7).to_le_bytes());
        let r = read_status(&p, &[0, 1, 2]).unwrap();
        assert_eq!(r, Report { armed: true, mode: FlightMode::Horizon, refuses: 1 << 7 });
        assert_eq!(refusal(r.refuses, true), Some("Close the throttle to arm"));
        let mut line = b"noise$M>".to_vec();
        line.extend([2, 101, 7, 8, 2 ^ 101 ^ 7 ^ 8, b'$']);
        assert_eq!(msp::take(&mut line), Some((101, vec![7, 8])));
        assert_eq!((msp::take(&mut line), line.len()), (None, 1));
    }

    /// The real Betaflight, with the factory's tune, holds the Seeker 3 steady: it hovers without a
    /// shake, turns the way the yaw stick points (its props turn out), rolls over in ACRO and stops.
    /// `cargo test --release --bin sim001 real_betaflight -- --ignored`.
    #[test]
    #[ignore = "needs betaflight/build_native.sh"]
    fn the_real_betaflight_flies_the_seeker() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let dir = std::env::temp_dir().join(format!("sim001_betaflight_seeker_{}", std::process::id()));
        let running = start(&binary(root), &dir, &settings_of("seeker3", root, &dir)).unwrap();
        let log = std::fs::read_to_string(dir.join("settings.log")).unwrap();
        assert!(!log.contains("ERROR"), "it takes every setting: {log}");
        let params = (simulation_aircraft::find("seeker3-betaflight").unwrap().params)();
        let core = Arc::new(Mutex::new(SimCore::new(params, vec![], false, 9002)));
        fly(core.clone(), running);
        let lean = |c: &SimCore| (c.domain.state.rot * Vec3::Y).angle_between(Vec3::Y).to_degrees();
        let until = |what: &str, secs: u64, ok: &dyn Fn(&SimCore) -> bool| {
            let end = Instant::now() + Duration::from_secs(secs);
            loop {
                let c = core.lock().unwrap();
                if ok(&c) {
                    println!(
                        "{what}: height {:.2} lean {:.1} omega {:.1}",
                        c.domain.state.pos.y,
                        lean(&c),
                        c.domain.state.omega
                    );
                    return;
                }
                let report = c.whoop_link.as_ref().unwrap().report();
                let why = format!(
                    "{what}: {report:?} at {} lean {:.1} omega {:.1} motors {:?}",
                    c.domain.state.pos,
                    lean(&c),
                    c.domain.state.omega,
                    &c.domain.last_cmd.out[..4]
                );
                drop(c);
                if Instant::now() > end {
                    stop();
                    panic!("{why}");
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let sticks = |set: &dyn Fn(&mut crate::sim::Sticks)| set(&mut core.lock().unwrap().domain.sticks);
        until("ready", 15, &|c| {
            c.whoop_link.as_ref().unwrap().report().is_some_and(|r| r.refuses == 0 && r.mode == FlightMode::Angle)
        });
        let ground = core.lock().unwrap().domain.state.pos.y;
        core.lock().unwrap().set_arm_switch(true);
        until("armed", 2, &|c| c.domain.armed);
        sticks(&|s| s.throttle = 0.42);
        until("up", 6, &|c| c.domain.state.pos.y > ground + 3.0);
        core.lock().unwrap().domain.state.pos.y += 40.0;
        sticks(&|s| s.throttle = 0.32);
        std::thread::sleep(Duration::from_millis(700));
        // A second in the hover: no shake and no spin.
        let (mut worst, mut most) = (0.0f32, 0.0f32);
        for _ in 0..200 {
            let c = core.lock().unwrap();
            (worst, most) = (worst.max(c.domain.state.omega.length()), most.max(lean(&c)));
            drop(c);
            std::thread::sleep(Duration::from_millis(5));
        }
        let climb = core.lock().unwrap().domain.state.vel.y;
        println!("hover: turns at most {worst:.2} rad/s, leans at most {most:.1}, climbs {climb:.1} m/s");
        assert!(worst < 0.6 && most < 5.0, "it is steady: {worst:.2} rad/s, {most:.1} degrees");
        assert!(climb.abs() < 4.0, "a third of the throttle hovers: {climb:.1} m/s");
        sticks(&|s| s.yaw = 0.5);
        until("turns right", 2, &|c| c.domain.state.omega.y < -1.5);
        // All the way, and let go: it stays armed, and stops without hunting.
        sticks(&|s| s.yaw = 1.0);
        until("turns fast", 2, &|c| c.domain.state.omega.y < -8.0);
        sticks(&|s| s.yaw = 0.0);
        std::thread::sleep(Duration::from_millis(500));
        let mut worst = 0.0f32;
        for _ in 0..100 {
            worst = worst.max(core.lock().unwrap().domain.state.omega.length());
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("after a turn: at most {worst:.2} rad/s");
        assert!(core.lock().unwrap().domain.armed && worst < 0.5, "it stops turning: {worst:.2} rad/s");
        core.lock().unwrap().apply(&crate::replay::Input::Mode(FlightMode::Acro));
        until("acro", 2, &|c| c.domain.mode == FlightMode::Acro);
        sticks(&|s| s.roll = 1.0);
        until("as fast as the factory's rates", 2, &|c| c.domain.state.omega.length().to_degrees() > 560.0);
        sticks(&|s| s.roll = 0.0);
        until("stops rolling", 1, &|c| c.domain.state.omega.length() < 0.5);
        stop();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The real Betaflight turns both quadcopters over with turtle mode, as its pilot does it: the
    /// switch on, arm, hold the stick to one side, the switch off, and then arm again to fly.
    #[test]
    #[ignore = "needs betaflight/build_native.sh"]
    fn the_real_betaflight_turns_them_over() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        for (aircraft, name) in [("air65", "air65"), ("seeker3-betaflight", "seeker3")] {
            let dir = std::env::temp_dir().join(format!("sim001_betaflight_turtle_{name}_{}", std::process::id()));
            let running = start(&binary(root), &dir, &settings_of(name, root, &dir)).unwrap();
            let log = std::fs::read_to_string(dir.join("settings.log")).unwrap();
            assert!(!log.contains("ERROR"), "it takes every setting: {log}");
            let params = (simulation_aircraft::find(aircraft).unwrap().params)();
            let core = Arc::new(Mutex::new(SimCore::new(params, vec![], false, 9002)));
            fly(core.clone(), running);
            let up = |c: &SimCore| (c.domain.state.rot * Vec3::Y).y;
            let until = |what: &str, secs: f32, ok: &dyn Fn(&SimCore) -> bool| {
                let end = Instant::now() + Duration::from_secs_f32(secs);
                while !ok(&core.lock().unwrap()) {
                    if Instant::now() > end {
                        let c = core.lock().unwrap();
                        let report = c.whoop_link.as_ref().unwrap().report();
                        let why =
                            format!("{name}, {what}: {report:?} {:.2} up, {:?}", up(&c), &c.domain.last_cmd.out[..4]);
                        drop(c);
                        stop();
                        panic!("{why}");
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            };
            let refuses = |c: &SimCore| c.whoop_link.as_ref().unwrap().report().map(|r| r.refuses);
            until("ready", 15.0, &|c| refuses(c) == Some(0));
            // Thrown, it tumbles, and Betaflight's gyro follows it. Again, if it lands on its feet.
            for spin in [5.4, 4.4, 6.4, 3.4, 7.4, 8.4] {
                if core.lock().unwrap().turned_over() {
                    break;
                }
                {
                    let mut c = core.lock().unwrap();
                    c.domain.state.pos.y += 1.2;
                    (c.domain.state.vel, c.domain.state.omega) = (Vec3::Y, Vec3::Z * spin);
                }
                std::thread::sleep(Duration::from_millis(1500));
            }
            until("on its back", 1.0, &|c| c.turned_over() && c.domain.state.vel.length() < 0.05);
            core.lock().unwrap().set_turtle_switch(true);
            until("turtle mode takes it as it lies", 3.0, &|c| refuses(c) == Some(0));
            core.lock().unwrap().set_arm_switch(true);
            until("armed in turtle mode", 2.0, &|c| c.domain.armed && c.domain.flipping);
            // Hold the stick until it passes its side, and let go. It can tumble on: then once more.
            // Hold the stick to the right, all the way. It goes over, and not on round.
            core.lock().unwrap().domain.sticks.roll = 1.0;
            until("goes over", 3.0, &|c| up(c) > 0.95 && c.domain.state.on_ground);
            std::thread::sleep(Duration::from_millis(700));
            core.lock().unwrap().domain.sticks.roll = 0.0;
            assert!(up(&core.lock().unwrap()) > 0.9);
            core.lock().unwrap().set_turtle_switch(false);
            until("disarms with the switch", 2.0, &|c| !c.domain.armed && !c.domain.flipping);
            core.lock().unwrap().set_arm_switch(false);
            until("ready again", 5.0, &|c| refuses(c) == Some(0));
            core.lock().unwrap().set_arm_switch(true);
            until("armed again", 2.0, &|c| c.domain.armed && !c.domain.flipping);
            let ground = core.lock().unwrap().domain.state.pos.y;
            core.lock().unwrap().domain.sticks.throttle = 0.6;
            until("flies on", 4.0, &|c| c.domain.state.pos.y > ground + 1.5 && up(c) > 0.9);
            assert_eq!(core.lock().unwrap().domain.resets, 0);
            stop();
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// The real Betaflight arms, lifts off, leans and levels, and flips in ACRO. It needs the build
    /// (betaflight/build_native.sh): `cargo test --release --bin sim001 real_betaflight -- --ignored`.
    #[test]
    #[ignore = "needs betaflight/build_native.sh"]
    fn the_real_betaflight_flies_the_whoop() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let dir = std::env::temp_dir().join(format!("sim001_betaflight_{}", std::process::id()));
        let base = std::fs::read_to_string(root.join("betaflight/air65.txt")).unwrap();
        let running = start(&binary(root), &dir, &settings(&base, None)).unwrap();
        let params = (simulation_aircraft::find("air65").unwrap().params)();
        let core = Arc::new(Mutex::new(SimCore::new(params, vec![], false, 9002)));
        fly(core.clone(), running);
        let lean = |c: &SimCore| (c.domain.state.rot * Vec3::Y).angle_between(Vec3::Y).to_degrees();
        let until = |what: &str, secs: u64, ok: &dyn Fn(&SimCore) -> bool| {
            let end = Instant::now() + Duration::from_secs(secs);
            loop {
                let c = core.lock().unwrap();
                if ok(&c) {
                    println!(
                        "{what}: height {:.2} lean {:.1} omega {:.1}",
                        c.domain.state.pos.y,
                        lean(&c),
                        c.domain.state.omega
                    );
                    return;
                }
                let report = c.whoop_link.as_ref().unwrap().report();
                let why = format!(
                    "{what}: {report:?} at {} lean {:.1}, motors {:?}",
                    c.domain.state.pos,
                    lean(&c),
                    c.domain.last_cmd
                );
                drop(c);
                if Instant::now() > end {
                    stop();
                    panic!("{why}");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let hold = |ms| std::thread::sleep(Duration::from_millis(ms));
        until("ready", 15, &|c| {
            c.whoop_link.as_ref().unwrap().report().is_some_and(|r| r.refuses == 0 && r.mode == FlightMode::Angle)
        });
        let ground = core.lock().unwrap().domain.state.pos.y;
        core.lock().unwrap().set_arm_switch(true);
        until("armed", 2, &|c| c.domain.armed);
        // The goggles show what Betaflight draws: its name, the mode, the simulated battery and its clock.
        until("the OSD", 3, &|c| {
            let osd = c.whoop_link.as_ref().unwrap().osd.as_ref().unwrap();
            let volts = format!("{:.1}", c.domain.state.voltage);
            osd.live()
                && osd.row(1).contains("AIR65")
                && osd.row(1).contains("ANGL")
                && osd.row(14).contains("00:0")
                && osd.row(14).contains(&volts)
        });
        {
            let c = core.lock().unwrap();
            let osd = c.whoop_link.as_ref().unwrap().osd.as_ref().unwrap();
            (0..osd.rows).for_each(|row| println!("|{}|", osd.row(row)));
        }
        core.lock().unwrap().domain.sticks.throttle = 0.55;
        until("up", 4, &|c| c.domain.state.pos.y > ground + 2.0);
        core.lock().unwrap().domain.sticks.throttle = 0.42;
        until("level", 2, &|c| lean(c) < 4.0);
        // All the way round, and let go: the nose stops without a wag.
        core.lock().unwrap().domain.sticks.yaw = 1.0;
        until("turns fast", 2, &|c| c.domain.state.omega.y < -9.0);
        core.lock().unwrap().domain.sticks.yaw = 0.0;
        hold(400);
        let mut wag = 0.0f32;
        for _ in 0..100 {
            wag = wag.max(core.lock().unwrap().domain.state.omega.y.abs());
            hold(5);
        }
        println!("after a turn: at most {wag:.2} rad/s");
        assert!(core.lock().unwrap().domain.armed && wag < 0.5, "it stops turning: {wag:.2} rad/s");
        core.lock().unwrap().domain.sticks.pitch = -0.4;
        // Betaflight leans by the rates' curve (70 at the centre, 670 at the end) and not in proportion:
        // 60° * (0.4 * 70 + 0.4² * 600) / 670 = 11°.
        until("leans forward", 2, &|c| lean(c) > 9.0 && c.domain.state.vel.length() > 0.5);
        hold(300);
        let leant = lean(&core.lock().unwrap());
        assert!((9.0..14.0).contains(&leant), "as far as the stick asks: {leant}");
        core.lock().unwrap().domain.sticks.pitch = -1.0;
        until("full stick", 2, &|c| lean(c) > 54.0);
        core.lock().unwrap().domain.sticks.pitch = 0.0;
        until("levels", 2, &|c| lean(c) < 4.0);
        {
            let mut c = core.lock().unwrap();
            c.apply(&crate::replay::Input::Mode(FlightMode::Acro));
            c.domain.state.pos.y += 20.0;
        }
        until("acro", 2, &|c| c.domain.mode == FlightMode::Acro);
        core.lock().unwrap().domain.sticks.roll = 1.0;
        until("rolls over", 2, &|c| lean(c) > 170.0);
        core.lock().unwrap().domain.sticks.roll = 0.0;
        // A crash: the pilot puts it back with the arm switch still on. It stays off until the switch
        // has moved, and then it flies again.
        {
            let mut c = core.lock().unwrap();
            c.whoop_link.as_mut().unwrap().aux =
                Some(visualization_pads::input::AuxChannels { ch5: 2000, ch6: 1000, ch7: 1000, ch8: 1000 });
            c.domain.sticks.throttle = 0.0;
            c.reset();
        }
        hold(1000);
        assert!(core.lock().unwrap().domain.state.pos.y < ground + 0.1, "it is on the ground at once");
        assert!(!core.lock().unwrap().domain.armed, "put back, it is off");
        let switch = |on: bool| {
            let mut c = core.lock().unwrap();
            c.whoop_link.as_mut().unwrap().aux.as_mut().unwrap().ch5 = if on { 2000 } else { 1000 };
            c.set_arm_switch(on);
        };
        switch(false);
        until("ready again", 5, &|c| c.whoop_link.as_ref().unwrap().report().is_some_and(|r| r.refuses == 0));
        switch(true);
        until("armed again", 2, &|c| c.domain.armed);
        core.lock().unwrap().domain.sticks.throttle = 0.55;
        until("up again", 4, &|c| c.domain.state.pos.y > ground + 2.0 && lean(c) < 6.0);
        // Betaflight stops in the air (Configurator's "Save and Reboot" does that): so do the motors,
        // and it starts again. (Its port is still the one that Configurator knows.)
        KEPT.lock().unwrap().as_mut().unwrap().child.kill().unwrap();
        until("motors stop", 1, &|c| !c.domain.armed && c.domain.last_cmd.out[0] == 0.0);
        switch(false);
        core.lock().unwrap().domain.sticks.throttle = 0.0;
        until("back", 10, &|c| c.whoop_link.as_ref().unwrap().report().is_some_and(|r| r.refuses == 0));
        switch(true);
        until("armed a third time", 2, &|c| c.domain.armed);
        switch(false);
        until("disarmed", 2, &|c| !c.domain.armed);
        stop();
        let _ = std::fs::remove_dir_all(dir);
    }
}

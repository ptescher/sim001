//! The flight computer (`--flight-computer LINE`): a computer between the TX15 and ArduPilot,
//! which the TX15 talks to on a serial line (UART) in CRSF instead of as a USB controller.
//! See `domains/aviation`.
//!
//! - The TX15's channels become the radio channels ArduPilot reads (`SimCore::uart_rc`). If the
//!   line goes quiet, the throttle channel drops below ArduPilot's failsafe level.
//! - The plane's state goes back down the line as CRSF telemetry, and so does ArduPilot's
//!   MAVLink (it connects to ArduPilot at `--autopilot`, default 127.0.0.1:5760). The
//!   ground station gets its telemetry from the TX15, not from ArduPilot.
//!
//! `LINE` is `tcp:PORT` (the sim listens: a virtual UART, for `--radio-uart` and for tests) or the
//! path of a serial device (a USB-serial adapter to the radio, or a real UART).
//! [`tx15`] is the other end of a virtual line: the TX15 stand-in for `--radio`.

use crate::betaflight;
use crate::sim::SimCore;
use aviation_computer::line::{BAUD, Line, nonblocking, open_device, read_some, write_all};
use aviation_computer::{FlightComputer, Handset, Screen, Vehicle};
use communication_traffic::Position;
use simulation_physics as physics;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Core = Arc<Mutex<SimCore>>;

/// Where the TX15 stand-in writes its screen for the station's tests (`--tx15-screen`): a JSON
/// file of what the lamps show, and the picture beside it, as SVG.
static SCREEN_FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

pub fn set_screen_file(path: std::path::PathBuf) {
    let _ = SCREEN_FILE.set(path);
}

/// Write what the screen shows to `path` (JSON) and `path` with the extension `svg`. The files
/// appear whole: a reader never sees half of one.
pub fn write_screen(path: &std::path::Path, screen: &Screen) -> std::io::Result<()> {
    let live = screen.last_frame.is_some();
    let json = format!(
        "{{\"live\":{live},\"mode\":\"{}\",\"armed\":{}}}",
        if live { screen.mode.replace('"', "") } else { "NO LINK".into() },
        live && screen.armed
    );
    let put = |to: std::path::PathBuf, text: String| -> std::io::Result<()> {
        let tmp = to.with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, to)
    };
    put(path.with_extension("svg"), screen.to_svg())?;
    put(path.to_path_buf(), json)
}

const TICK: Duration = Duration::from_millis(4);

pub struct Config {
    /// `tcp:PORT` or a serial device.
    pub line: String,
    /// Where ArduPilot's MAVLink is.
    pub autopilot: String,
    /// The pilot box, where the sim's origin is on the earth.
    pub home: Position,
    /// The bytes a second that MAVLink may use on the line (`--mavlink-rate`), if not the default.
    pub mavlink_rate: Option<f32>,
}

/// What the line carries of MAVLink: what was asked for, else a real radio's thin share, else the
/// virtual line's.
fn mavlink_rate(on_radio: bool, asked: Option<f32>) -> f32 {
    asked.unwrap_or(if on_radio { 1000.0 } else { aviation_computer::MAVLINK_RATE })
}

/// The plane as the flight computer reports it.
pub fn vehicle(c: &SimCore, home: &Position) -> Vehicle {
    let s = &c.domain.state;
    let (roll, pitch, heading) = physics::euler(s.rot);
    let p = home.moved(-s.pos.z, s.pos.x, s.pos.y);
    let (armed, mode) = if c.params.betaflight.is_some() {
        (c.domain.armed, betaflight::telemetry_name(c.domain.mode).to_string())
    } else if !c.ap.enabled {
        // Nothing arms the plane without an autopilot: its motors are always live.
        (true, c.domain.mode.label().to_string())
    } else {
        c.ap.vehicle().map(|(a, m)| (a, m.to_string())).unwrap_or((false, "-".into()))
    };
    let soc = (1.0 - s.used_mah / c.params.battery_capacity_mah).clamp(0.0, 1.0);
    Vehicle {
        armed,
        mode,
        volts: s.voltage,
        amps: s.current,
        used_mah: s.used_mah.max(0.0) as u32,
        percent: (soc * 100.0).round() as u8,
        roll,
        pitch,
        yaw: heading,
        lat: p.lat,
        lon: p.lon,
        alt: p.alt,
        ground_speed: (s.vel.x.powi(2) + s.vel.z.powi(2)).sqrt(),
        airspeed: s.airspeed,
        climb: s.vel.y,
        heading: heading.to_degrees().rem_euclid(360.0),
        // The whoop has no GPS.
        sats: if c.params.whoop { 0 } else { 12 },
    }
}

/// Starts the flight computer on its line. On a serial device (the real TX15 on its USB cable),
/// it also listens on a local port for the ground station's relay, and returns its address: what
/// the radio forwards up for the ground station comes out there, and what the ground station
/// sends goes down to the radio, which carries it up to the plane.
pub fn spawn(core: Core, cfg: Config) -> std::io::Result<Option<SocketAddr>> {
    let listener = match cfg.line.strip_prefix("tcp:") {
        Some(port) => {
            let l = TcpListener::bind((
                "127.0.0.1",
                port.parse::<u16>().map_err(|e| std::io::Error::new(ErrorKind::InvalidInput, e))?,
            ))?;
            println!("flight computer: waiting for the TX15 on {}", l.local_addr()?);
            Some(l)
        }
        None => None,
    };
    let device = if listener.is_none() { Some(open_device(&cfg.line)?) } else { None };
    let ground_station = if device.is_some() {
        let l = TcpListener::bind("127.0.0.1:0")?;
        l.set_nonblocking(true)?;
        println!("flight computer: the ground station connects to {}", l.local_addr()?);
        Some(l)
    } else {
        None
    };
    let gs_addr = ground_station.as_ref().map(|l| l.local_addr()).transpose()?;
    if device.is_some() {
        println!("flight computer: on {} at {BAUD} baud", cfg.line);
    }
    std::thread::Builder::new().name("flight-computer".into()).spawn(move || {
        let mut device = device;
        loop {
            let line = match (&listener, device.take()) {
                (_, Some(d)) => d,
                (Some(l), None) => match l.accept() {
                    Ok((s, _)) => Line::Tcp(s),
                    Err(_) => continue,
                },
                (None, None) => return,
            };
            run(&core, &cfg, nonblocking(line), ground_station.as_ref());
            {
                let mut c = core.lock().unwrap();
                (c.uart_rc, c.uart_quiet) = (None, false);
            }
            if listener.is_none() {
                // A serial device that went away (the radio was unplugged and plugged in again)
                // is a dead descriptor: open it again when it is back, and say so.
                println!("flight computer: lost {}; waiting for it to come back", cfg.line);
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    if let Ok(d) = open_device(&cfg.line) {
                        println!("flight computer: on {} again", cfg.line);
                        device = Some(d);
                        break;
                    }
                }
            }
        }
    })?;
    Ok(gs_addr)
}

/// The sim's own pipe to ArduPilot's MAVLink, reconnecting when it drops.
fn connect_autopilot(addr: &str) -> Option<TcpStream> {
    use std::net::ToSocketAddrs;
    let a = addr.to_socket_addrs().ok()?.next()?;
    let s = TcpStream::connect_timeout(&a, Duration::from_millis(500)).ok()?;
    let _ = (s.set_nonblocking(true), s.set_nodelay(true));
    Some(s)
}

/// One TX15 on the line, until it hangs up.
fn run(core: &Core, cfg: &Config, mut line: Line, ground_station: Option<&TcpListener>) {
    let mut gs: Option<TcpStream> = None;
    let start = Instant::now();
    // The widget on the radio decodes this with a small CPU allowance per call: a real radio gets
    // less MAVLink than the virtual one the tests use.
    #[cfg(unix)]
    let on_radio = matches!(line, Line::Device(_));
    #[cfg(not(unix))]
    let on_radio = false;
    let mut fc = FlightComputer::with_mavlink_rate(mavlink_rate(on_radio, cfg.mavlink_rate));
    let mut autopilot: Option<TcpStream> = None;
    // Without ArduPilot in this sim, one that runs here is another sim's.
    let mut next_connect = if core.lock().unwrap().ap.enabled { 0.0 } else { f64::INFINITY };
    // The radio has sent its channels at least once. Until then the pilot's other controls fly;
    // from then on a line gone quiet is a lost radio.
    let mut spoken = false;
    let mut buf = [0u8; 4096];
    let (mut heard, mut sent, mut next_report, mut was_up) = (0usize, 0usize, 2.0, false);
    loop {
        let now = start.elapsed().as_secs_f64();
        match read_some(&mut line, &mut buf) {
            None => return,
            Some(n) => {
                heard += n;
                fc.from_line(&buf[..n], now)
            }
        }
        // Say how the line is doing: what the TX15 sends, and whether the link is up.
        if now >= next_report {
            let up = fc.link_up(now);
            if up != was_up || heard > 0 || sent > 0 {
                let ch = fc.channels(now);
                println!(
                    "flight computer: link {} ({} bytes heard, {} sent in the last 2 s, quality {} %); roll {} pitch {} throttle {} yaw {} arm {} mode {}",
                    if up { "up" } else { "down" },
                    heard,
                    sent,
                    fc.quality(now),
                    ch[0],
                    ch[1],
                    ch[2],
                    ch[3],
                    ch[4],
                    ch[7]
                );
            }
            (was_up, heard, sent, next_report) = (up, 0, 0, now + 2.0);
        }
        if autopilot.is_none() && now >= next_connect {
            autopilot = connect_autopilot(&cfg.autopilot);
            next_connect = now + 1.0;
        }
        if let Some(ap) = &mut autopilot {
            match ap.read(&mut buf) {
                Ok(0) => autopilot = None,
                Ok(n) => fc.from_autopilot(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => autopilot = None,
            }
        }
        if let Some(ap) = &mut autopilot {
            let up = fc.take_for_autopilot();
            if !up.is_empty() {
                let mut s = &*ap;
                if s.write_all(&up).is_err() {
                    autopilot = None;
                }
            }
        }
        // The ground station's relay: what it says goes down to the radio, and what the radio
        // forwards for it comes out here.
        if let Some(l) = ground_station {
            if gs.is_none()
                && let Ok((s, _)) = l.accept()
            {
                let _ = (s.set_nonblocking(true), s.set_nodelay(true));
                gs = Some(s);
            }
            if let Some(s) = &mut gs {
                let mut keep = true;
                match s.read(&mut buf) {
                    Ok(0) => keep = false,
                    Ok(n) => fc.from_ground_station(&buf[..n]),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => keep = false,
                }
                let up = fc.take_for_ground_station();
                if keep && !up.is_empty() && s.write_all(&up).is_err() {
                    keep = false;
                }
                if !keep {
                    gs = None;
                }
            }
            // Nobody reads ArduPilot's MAVLink without a ground station: send the radio only what it shows.
            fc.set_ground_station(gs.is_some());
        }
        let v = {
            let mut c = core.lock().unwrap();
            spoken |= fc.link_up(now);
            c.uart_rc = spoken.then(|| fc.channels(now));
            c.uart_quiet = !spoken;
            vehicle(&c, &cfg.home)
        };
        // ArduPilot's own heartbeat says the mode best: the console's report only comes when the
        // ground station is connected and hears it.
        let mut v = v;
        if let Some((armed, mode)) = fc.autopilot_mode() {
            (v.armed, v.mode) = (armed, mode.to_string());
        }
        let down = fc.to_line(&v, now);
        sent += down.len();
        if !down.is_empty() && !write_all(&mut line, &down) {
            return;
        }
        std::thread::sleep(TICK);
    }
}

/// The TX15 stand-in for `--radio`: the other end of a virtual line to the flight computer. It
/// listens for the radio relay (which takes the place of the ground station's link to the
/// plane), puts the pilot's controls on the line as the TX15 would, and passes the MAVLink that
/// comes down to the relay, and what the relay sends to the line. Returns where it listens.
pub fn tx15(core: Core, line: &str) -> std::io::Result<SocketAddr> {
    core.lock().unwrap().uart_stand_in = true;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let uart = line.strip_prefix("tcp:").unwrap_or(line).to_string();
    std::thread::Builder::new().name("tx15".into()).spawn(move || {
        for relay in listener.incoming().flatten() {
            let _ = relay.set_nonblocking(true);
            let Some(plane) = (|| {
                use std::net::ToSocketAddrs;
                let a = uart.to_socket_addrs().ok()?.next()?;
                TcpStream::connect_timeout(&a, Duration::from_secs(2)).ok()
            })() else {
                continue; // the relay sees the link close and tries again
            };
            bridge(&core, relay, nonblocking(Line::Tcp(plane)));
        }
    })?;
    Ok(addr)
}

fn bridge(core: &Core, mut relay: TcpStream, mut line: Line) {
    let start = Instant::now();
    let mut handset = Handset::new();
    let mut buf = [0u8; 4096];
    let mut screen_written = Instant::now() - Duration::from_secs(1);
    loop {
        let now = start.elapsed().as_secs_f64();
        if let Some(path) = SCREEN_FILE.get().filter(|_| screen_written.elapsed() > Duration::from_millis(250)) {
            screen_written = Instant::now();
            let _ = write_screen(path, &handset.screen);
        }
        let pilot = core.lock().unwrap().pilot_channels();
        for (i, us) in pilot.iter().enumerate() {
            handset.channels[i] = *us;
        }
        match relay.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => handset.send_mavlink(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(_) => return,
        }
        let up = handset.to_line(now);
        if !up.is_empty() && !write_all(&mut line, &up) {
            return;
        }
        match read_some(&mut line, &mut buf) {
            None => return,
            Some(n) => handset.from_line(&buf[..n], now),
        }
        let down = handset.take_mavlink();
        if !down.is_empty() && !write_all(&mut Line::Tcp(relay.try_clone().unwrap()), &down) {
            return;
        }
        std::thread::sleep(TICK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mavlink_rate_can_be_asked_for() {
        assert_eq!(mavlink_rate(false, None), aviation_computer::MAVLINK_RATE);
        assert_eq!(mavlink_rate(true, None), 1000.0);
        assert_eq!(mavlink_rate(true, Some(20_000.0)), 20_000.0);
    }

    /// The whoop reports itself in Betaflight's words. ACRO is `AIR` there, because air mode is on.
    #[test]
    fn the_whoop_reports_betaflights_modes() {
        use crate::sim::FlightMode;
        let params = (simulation_aircraft::find("air65").unwrap().params)();
        let mut c = SimCore::new(params, vec![], false, 9002);
        let home = Position::new(-35.363261, 149.16523, 584.0);
        let mut report = |mode, on| {
            c.domain.mode = mode;
            c.set_arm_switch(on);
            let v = vehicle(&c, &home);
            (v.mode, v.armed, v.sats)
        };
        assert_eq!(report(FlightMode::Angle, false), ("ANGL".into(), false, 0));
        assert_eq!(report(FlightMode::Horizon, true), ("HOR".into(), true, 0));
        assert_eq!(report(FlightMode::Acro, true), ("AIR".into(), true, 0));
        // The Seeker 3 has a GPS.
        let params = (simulation_aircraft::find("seeker3-betaflight").unwrap().params)();
        let v = vehicle(&SimCore::new(params, vec![], false, 9002), &home);
        assert_eq!((v.mode.as_str(), v.sats), ("ANGL", 12));
    }

    #[test]
    fn the_screen_is_written_for_the_station_as_json_and_a_picture() {
        let dir = std::env::temp_dir().join(format!("sim001_screen_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tx15.json");
        let mut screen = Screen { mode: "FBWA".into(), armed: true, last_frame: Some(0.0), ..Default::default() };
        write_screen(&path, &screen).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"live":true,"mode":"FBWA","armed":true}"#);
        assert!(std::fs::read_to_string(path.with_extension("svg")).unwrap().contains(">FBWA<"));
        screen.last_frame = None;
        write_screen(&path, &screen).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"live":false,"mode":"NO LINK","armed":false}"#);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    fn read_for(s: &mut TcpStream, want: usize, secs: u64) -> Vec<u8> {
        s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        let end = Instant::now() + Duration::from_secs(secs);
        let (mut got, mut buf) = (vec![], [0u8; 4096]);
        while got.len() < want && Instant::now() < end {
            if let Ok(n) = s.read(&mut buf) {
                got.extend_from_slice(&buf[..n]);
            }
        }
        got
    }

    /// The plane without a flight controller says its mode, too.
    #[test]
    fn a_plane_without_an_autopilot_has_telemetry() {
        let home = Position::new(-35.363261, 149.16523, 584.0);
        let c = SimCore::new((simulation_aircraft::find("t1s-ranger").unwrap().params)(), vec![], false, 9002);
        let v = vehicle(&c, &home);
        assert_eq!((v.armed, v.mode.as_str()), (true, "MANUAL"));
        assert!(v.volts > 10.0);
    }

    /// These wait on the clock, on a connection or on a program: CI leaves them out (`--skip real_time::`).
    mod real_time {
        use super::*;

        /// The whole chain in the sim: the pilot's sticks leave a TX15 stand-in on a UART, the flight
        /// A TX15 on its USB cable is a serial device. This one is a pseudo-terminal, with a radio on
        /// the master side that does what the radio's script does: it sends the channels, reads the
        /// telemetry, and carries MAVLink for the ground station both ways.
        #[cfg(unix)]
        #[test]
        fn a_tx15_on_a_serial_device_flies_the_plane_and_carries_the_ground_station() {
            use aviation_crsf as crsf;
            use std::os::fd::FromRawFd;
            // SAFETY: openpty fills two descriptors and a name; they are ours to own.
            let (master, name) = unsafe {
                let (mut m, mut s) = (0, 0);
                let mut name = [0 as libc::c_char; 128];
                assert_eq!(
                    libc::openpty(&mut m, &mut s, name.as_mut_ptr(), std::ptr::null_mut(), std::ptr::null_mut()),
                    0
                );
                libc::close(s);
                (std::fs::File::from_raw_fd(m), std::ffi::CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned())
            };
            let core: Core = Arc::new(Mutex::new(SimCore::new(
                (simulation_aircraft::find("t1s-vtol").unwrap().params)(),
                vec![],
                true,
                9002,
            )));
            let home = Position::new(-35.363261, 149.16523, 584.0);
            let gs_addr =
                spawn(core.clone(), Config { line: name, autopilot: "127.0.0.1:1".into(), home, mavlink_rate: None })
                    .unwrap()
                    .expect("a ground station port");

            let mut radio = master;
            let mut ground_station = TcpStream::connect(gs_addr).unwrap();
            ground_station.write_all(b"a command from the ground station").unwrap();
            // The radio sends its channels, and reads what comes down, for a while.
            let mut channels = [1500u16; 16];
            channels[0] = 1900;
            let (mut framer, mut seen, mut carried) = (crsf::Framer::default(), vec![], vec![]);
            let mut heard = false;
            let end = Instant::now() + Duration::from_secs(4);
            let mut buf = [0u8; 4096];
            while Instant::now() < end {
                radio.write_all(&crsf::rc_frame(&channels)).unwrap();
                if carried.is_empty() {
                    // The radio carries what the ground station sent on to the plane, and telemetry up.
                    radio
                        .write_all(&crsf::envelopes(crsf::ADDR_RADIO, b"telemetry for the ground station").concat())
                        .unwrap();
                }
                std::thread::sleep(Duration::from_millis(20));
                // SAFETY: a plain non-blocking read on a descriptor we own.
                let n = unsafe {
                    let fl = libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&radio), libc::F_GETFL);
                    libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&radio), libc::F_SETFL, fl | libc::O_NONBLOCK);
                    libc::read(std::os::fd::AsRawFd::as_raw_fd(&radio), buf.as_mut_ptr() as *mut _, buf.len())
                };
                if n > 0 {
                    for f in framer.push(&buf[..n as usize]) {
                        if f.kind == crsf::TYPE_MAVLINK_ENVELOPE && f.addr == crsf::ADDR_RADIO {
                            carried.extend_from_slice(crsf::envelope_data(&f.payload));
                        }
                        seen.push(f.kind);
                    }
                }
                ground_station.set_read_timeout(Some(Duration::from_millis(1))).unwrap();
                let mut got = [0u8; 256];
                if let Ok(n) = ground_station.read(&mut got)
                    && got[..n].windows(16).any(|w| w == b"telemetry for th")
                {
                    heard = true;
                }
                // The command shares the radio's thin MAVLink allowance (1000 bytes a second), so it can
                // come down a few ticks after the telemetry went up: wait for both.
                if heard && carried.len() >= b"a command from the ground station".len() {
                    assert!(seen.contains(&crsf::TYPE_ATTITUDE), "attitude came down the cable: {seen:?}");
                    assert!(seen.contains(&crsf::TYPE_BATTERY), "battery came down the cable");
                    assert_eq!(
                        carried, b"a command from the ground station",
                        "the ground station's command went down to the radio"
                    );
                    assert!(core.lock().unwrap().rc_channels()[0] >= 1890, "the roll stick went through the cable");
                    return;
                }
            }
            panic!("the ground station heard the telemetry: {heard}; seen {seen:?}, carried {carried:?}");
        }

        /// computer gives them to ArduPilot as radio channels, ArduPilot's MAVLink comes back down the
        /// same UART to the "station", and the station's bytes reach ArduPilot.
        #[test]
        fn sticks_go_up_and_the_stations_telemetry_comes_down_the_uart() {
            let core: Core = Arc::new(Mutex::new(SimCore::new(
                (simulation_aircraft::find("t1s-vtol").unwrap().params)(),
                vec![],
                true,
                9002,
            )));
            // ArduPilot's MAVLink port: a stand-in that sends a message and keeps what it gets.
            let ap = TcpListener::bind("127.0.0.1:0").unwrap();
            let ap_addr = ap.local_addr().unwrap().to_string();
            let received = Arc::new(Mutex::new(vec![]));
            // One whole MAVLink 2 message (ATTITUDE, 88 bytes of payload): the flight computer passes
            // on whole messages only, never a stream of bytes cut anywhere.
            let mut hello = vec![0xFD, 88, 0, 0, 0, 1, 1, 30, 0, 0];
            hello.extend((0..88u8).map(|b| b + 1));
            hello.extend([0, 0]);
            {
                let (received, hello) = (received.clone(), hello.clone());
                std::thread::spawn(move || {
                    let (mut s, _) = ap.accept().unwrap();
                    s.write_all(&hello).unwrap();
                    s.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
                    let mut buf = [0u8; 256];
                    loop {
                        if let Ok(n) = s.read(&mut buf) {
                            received.lock().unwrap().extend_from_slice(&buf[..n]);
                        }
                    }
                });
            }
            let port = free_port();
            let home = Position::new(-35.363261, 149.16523, 584.0);
            spawn(core.clone(), Config { line: format!("tcp:{port}"), autopilot: ap_addr, home, mavlink_rate: None })
                .unwrap();
            let tx15_addr = tx15(core.clone(), &format!("tcp:127.0.0.1:{port}")).unwrap();
            // The station connects where the radio relay would.
            let mut station = TcpStream::connect(tx15_addr).unwrap();
            station.write_all(b"from the station").unwrap();

            core.lock().unwrap().domain.sticks.roll = 1.0;
            let down = read_for(&mut station, 100, 5);
            assert_eq!(down, hello, "ArduPilot's bytes arrive whole through the line");
            let end = Instant::now() + Duration::from_secs(3);
            while Instant::now() < end && !received.lock().unwrap().windows(16).any(|w| w == b"from the station") {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(
                received.lock().unwrap().windows(16).any(|w| w == b"from the station"),
                "the station's bytes reach ArduPilot"
            );
            let c = core.lock().unwrap();
            let rc = c.rc_channels();
            assert!(rc[0] >= 1995, "the roll stick went through the UART: {rc:?}");
            assert!(c.uart_rc.is_some());
        }

        /// A radio that is plugged in and says nothing leaves the keyboard to fly: ArduPilot does not
        /// hear a lost radio before there was one. When it speaks it flies, and then a loss is a loss.
        #[test]
        fn a_silent_radio_leaves_the_keyboard_to_fly() {
            let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            let params = (simulation_aircraft::find("seeker3").unwrap().params)();
            let core: Core = Arc::new(std::sync::Mutex::new(SimCore::new(params, vec![], true, 9002)));
            let home = Position::new(-35.363261, 149.16523, 584.0);
            let cfg = Config { line: format!("tcp:{port}"), autopilot: "127.0.0.1:1".into(), home, mavlink_rate: None };
            spawn(core.clone(), cfg).unwrap();
            let mut radio = TcpStream::connect(("127.0.0.1", port)).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            {
                let mut c = core.lock().unwrap();
                c.domain.sticks.roll = 1.0;
                assert_eq!(c.rc_channels()[0], 2000, "the keys reach ArduPilot");
                assert!(c.uart_quiet);
            }
            let mut handset = Handset::new();
            handset.channels = [1500; 16];
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(400) {
                radio.write_all(&handset.to_line(start.elapsed().as_secs_f64())).unwrap();
                std::thread::sleep(Duration::from_millis(5));
            }
            {
                let c = core.lock().unwrap();
                assert!(c.rc_channels()[0].abs_diff(1500) < 3 && !c.uart_quiet, "the radio flies");
            }
            std::thread::sleep(Duration::from_millis(900));
            let c = core.lock().unwrap();
            assert!(c.rc_channels()[2] <= aviation_computer::FAILSAFE_THROTTLE, "and its loss is a failsafe");
        }
    }
}

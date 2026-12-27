//! A radio on its serial line in the cockpit (`--tx15-serial`): its sticks fly the drone, and it
//! shows the drone's telemetry, as it does with the sim.

use aviation_computer::line::{Line, open_device, read_some, write_all};
use aviation_computer::{FlightComputer, Vehicle, plane_sticks};
use bevy::math::{EulerRot, Quat};
use bevy::prelude::Resource;
use recreation_towers::seat::Mission;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    NoRadio,
    /// Plugged in, and it sends no sticks.
    Silent,
    /// Roll, pitch, throttle, yaw.
    Sticks([f32; 4]),
}

/// What the radio does now.
#[derive(Resource, Clone, Default)]
pub struct Radio(pub Arc<Mutex<State>>);

/// What the radio shows of the drone. It has no voltage: the game counts a battery in seconds.
pub fn vehicle(m: &Mission) -> Vehicle {
    let q = Quat::from_array(m.attitude);
    let (yaw, pitch, roll) =
        if q.length_squared() > 0.5 { q.normalize().to_euler(EulerRot::YXZ) } else { (0.0, 0.0, 0.0) };
    let speed = m.vel.length();
    Vehicle {
        armed: true,
        mode: if m.in_contact { "PILOT" } else { "NO LINK" }.into(),
        roll: -roll,
        pitch,
        yaw: -yaw,
        alt: m.obs.alt,
        ground_speed: speed,
        airspeed: speed,
        heading: (-yaw).to_degrees().rem_euclid(360.0),
        ..Default::default()
    }
}

/// Serves the radio on `device` until the program ends. It may be unplugged and plugged in again.
pub fn serve(device: String, radio: Radio, drone: impl Fn() -> Option<Mission> + Send + 'static) {
    std::thread::spawn(move || {
        loop {
            match open_device(&device) {
                Ok(line) => run(line, &radio, &drone),
                Err(e) => eprintln!("--tx15-serial {device}: {e}"),
            }
            *radio.0.lock().unwrap() = State::NoRadio;
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// One radio on the line, until it hangs up.
fn run(mut line: Line, radio: &Radio, drone: &impl Fn() -> Option<Mission>) {
    let start = Instant::now();
    let mut fc = FlightComputer::new();
    fc.set_ground_station(false);
    let mut buf = [0u8; 4096];
    loop {
        let now = start.elapsed().as_secs_f64();
        match read_some(&mut line, &mut buf) {
            None => return,
            Some(n) => fc.from_line(&buf[..n], now),
        }
        *radio.0.lock().unwrap() = plane_sticks(&fc.channels(now)).map_or(State::Silent, State::Sticks);
        let down = drone().map(|m| fc.to_line(&vehicle(&m), now)).unwrap_or_default();
        if !write_all(&mut line, &down) {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aviation_computer::Handset;
    use aviation_computer::line::nonblocking;
    use std::io::{Read, Write};

    fn mission() -> Mission {
        let mut m = crate::cockpit::tests::mission(None);
        m.attitude = Quat::from_euler(EulerRot::YXZ, -1.0, 0.2, -0.3).to_array();
        m
    }

    /// The attitude is an aircraft's: right wing down, nose up and to the right are positive.
    #[test]
    fn the_drone_has_an_aircrafts_attitude() {
        let v = vehicle(&mission());
        assert!((v.roll - 0.3).abs() < 1e-3 && (v.pitch - 0.2).abs() < 1e-3 && (v.yaw - 1.0).abs() < 1e-3, "{v:?}");
    }

    /// These wait on the clock, on a connection or on a program: CI leaves them out (`--skip real_time::`).
    mod real_time {
        use super::*;

        #[test]
        fn the_radio_sends_its_sticks_and_gets_telemetry() {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let mut end = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
            let line = nonblocking(Line::Tcp(l.accept().unwrap().0));
            let radio = Radio::default();
            let shared = radio.clone();
            std::thread::spawn(move || run(line, &shared, &|| Some(mission())));
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(*radio.0.lock().unwrap(), State::Silent, "it is there, and sends nothing yet");
            let mut handset = Handset::new();
            handset.channels = [1500; 16];
            (handset.channels[0], handset.channels[2]) = (2000, 1700);
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(400) {
                end.write_all(&handset.to_line(start.elapsed().as_secs_f64())).unwrap();
                std::thread::sleep(Duration::from_millis(5));
            }
            let state = *radio.0.lock().unwrap();
            let State::Sticks([roll, _, throttle, _]) = state else { panic!("{state:?}") };
            assert!((roll - 1.0).abs() < 0.01 && (throttle - 0.7).abs() < 0.01, "{state:?}");
            let mut heard = [0u8; 4096];
            let n = end.read(&mut heard).unwrap();
            assert!(heard[..n].windows(5).any(|w| w == b"PILOT"), "the mode is on the radio's screen");
        }
    }
}

//! On-screen display: telemetry, warnings, stick gauges, help and controller debug.

use crate::SharedSim;
use crate::betaflight;
use crate::camera::CamState;
use crate::input::{Action, PilotInput, Profile};
use crate::sim::{SimCore, wrap_deg};
use crate::takeoff::{self, Hands};
use crate::theme::{P, alpha, color, geometry};
use crate::{surface, terrain};
use bevy::prelude::*;
use simulation_physics::{self as physics, Phase};
use visualization_engine::RenderSettings;

#[derive(Component)]
pub struct OsdText;
#[derive(Component)]
pub struct CenterText;
#[derive(Component)]
pub struct HelpText;
#[derive(Component)]
pub struct RawText;
#[derive(Component)]
pub struct NoticeText;
#[derive(Component)]
pub struct StickDot(pub u8);

/// A part of the sim's own readings, which the goggles do not have (see `osd`).
#[derive(Component)]
pub struct Reading;

#[derive(Resource, Default)]
pub struct HudState {
    pub show_help: bool,
    /// The readings are there in the goggles too (F8).
    pub readings: bool,
    /// The middle of the HUD shows the steps to take off (see [`crate::takeoff_panel`]).
    pub steps_shown: bool,
    pub steps: takeoff::List,
    /// Whether the plane has taken off.
    pub watch: takeoff::Watch,
    notice: String,
    notice_timer: f32,
}

const HELP: &str = "\
CONTROLS (keyboard)
  W/S or Up/Down   pitch (S = nose up)
  A/D or Left/Right roll      Q/E  rudder
  Shift / Ctrl     throttle up / down   1-5 = 20..100%   0 = cut
  Space            hand launch (or hold throttle >55%)
  R                reset to hand        V  fresh battery
  M                flight mode (MANUAL / ANGLE / ACRO; on Betaflight: ANGLE / HORIZON / ACRO)
  B                on Betaflight: arm / disarm (with the throttle closed)
  L                low/high rates       X  differential thrust
  C                camera (LOS / chase / FPV)   Z  LOS auto-zoom
  O                sound on / off
  G                pylon race   T  tag   (the same key again stops the game)
  K                trick lessons / call-outs / freestyle / off
  I                show / hide the places in the sky that start the games
  [ ]  wind speed   , .  wind direction   /  turbulence
  F8 readings in the goggles (FPV on Betaflight)
  F5 / F6 render resolution down / up (F7: automatic)
  P pause   F2 radio calibration   F3 raw controller axes   F4 radio/gamepad profile
ARDUPILOT MODE
  B  arm switch (RC7)   N  next mode on RC8 (MANUAL FBWA CRUISE AUTO RTL LOITER)
  J  control: ArduPilot / direct (sticks + sim modes, M cycles them)
SWITCH PRO CONTROLLER (mode 2)
  Left stick: rudder + throttle up/down   Right stick: roll + pitch
  ZL cut  ZR throttle up  B launch  + reset  A camera  X mode  Y rates
  L AP arm  R AP mode  - pause  D-up zoom  HOME controller diagram
Esc closes help / overlays / calibration. H / F1 toggles this help";

pub fn spawn_hud(commands: &mut Commands) {
    let font = |s: f32| TextFont { font_size: FontSize::Px(s), ..default() };
    // Screens over the 3D view, in the console's colours (see crate::theme).
    let panel = BackgroundColor(alpha(P.screen, 0.62));
    let edge = BorderColor::all(alpha(P.bezel_edge, 0.9));

    commands.spawn((
        Reading,
        Node {
            position_type: PositionType::Absolute,
            top: px(10.0),
            left: px(10.0),
            padding: px(8.0).all(),
            border: px(1.0).all(),
            border_radius: BorderRadius::all(px(geometry::SCREEN_RADIUS)),
            ..default()
        },
        panel,
        edge,
        children![(OsdText, Text::default(), font(14.0), TextColor(color(P.text)))],
    ));
    commands.spawn((
        CenterText,
        Text::default(),
        font(26.0),
        TextColor(color(P.caution)),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            top: percent(30.0),
            left: percent(0.0),
            right: percent(0.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
    ));
    commands.spawn((
        NoticeText,
        Text::default(),
        font(16.0),
        TextColor(color(P.info)),
        Node { position_type: PositionType::Absolute, bottom: px(12.0), left: px(12.0), ..default() },
    ));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            bottom: px(40.0),
            right: px(10.0),
            padding: px(8.0).all(),
            border: px(1.0).all(),
            border_radius: BorderRadius::all(px(geometry::SCREEN_RADIUS)),
            ..default()
        },
        panel,
        edge,
        HelpText,
        Visibility::Hidden,
        children![(Text::new(HELP), font(12.0), TextColor(color(P.text)))],
    ));
    commands.spawn((
        RawText,
        Text::default(),
        font(13.0),
        TextColor(color(P.text)),
        panel,
        Node {
            position_type: PositionType::Absolute,
            top: px(150.0),
            right: px(10.0),
            padding: px(6.0).all(),
            ..default()
        },
        Visibility::Hidden,
    ));

    // Stick gauges (transmitter view, mode 2: left = yaw/throttle, right = roll/pitch).
    for (i, right) in [(0u8, 120.0), (1u8, 10.0)] {
        commands.spawn((
            Reading,
            Node {
                position_type: PositionType::Absolute,
                top: px(10.0),
                right: px(right),
                width: px(100.0),
                height: px(100.0),
                border: px(2.0).all(),
                border_radius: BorderRadius::all(px(8.0)),
                ..default()
            },
            BorderColor::all(color(P.bezel_edge)),
            panel,
            children![(
                StickDot(i),
                Node {
                    position_type: PositionType::Absolute,
                    width: px(12.0),
                    height: px(12.0),
                    left: px(42.0),
                    top: px(42.0),
                    border_radius: BorderRadius::all(px(6.0)),
                    ..default()
                },
                BackgroundColor(color(P.caution)),
            )],
        ));
    }
}

/// The top line for a quadcopter on Betaflight.
fn whoop_line(c: &SimCore, beeper: bool) -> String {
    // The real Betaflight has its own rates.
    let on = match &c.whoop_link {
        Some(link) if link.report().is_some() => "Betaflight",
        Some(_) => "waiting for Betaflight",
        None if c.domain.high_rates => "high rates",
        None => "low rates",
    };
    format!(
        "{} | {} | {on}{}{}",
        c.domain.mode.label(),
        if c.domain.armed { "ARMED" } else { "DISARMED" },
        if beeper { " | BEEPER" } else { "" },
        if c.domain.turtle { " | TURTLE" } else { "" }
    )
}

/// The radio on the serial line: `None` without one, else whether its channels arrive.
fn serial_line(c: &SimCore) -> Option<bool> {
    if c.uart_quiet {
        return Some(false);
    }
    c.uart_rc.filter(|_| !c.uart_stand_in).map(|rc| aviation_computer::plane_sticks(&rc).is_some())
}

/// What to do when the radio is on the line and says nothing.
const QUIET: &str = "NO STICKS FROM THE RADIO: THE KEYBOARD FLIES\nOn the radio, put the SIM001FC widget on a screen of this model\n(Model, Screen setup)";

/// What the pilot flies with: a radio over USB or on its serial line, a gamepad or the keyboard.
fn hands(c: &SimCore, input: &PilotInput) -> Hands {
    match input.profile {
        _ if input.radio_aux.is_some() || serial_line(c) == Some(true) => Hands::Radio,
        Some(Profile::Radio) => Hands::Radio,
        Some(Profile::Gamepad) => Hands::Gamepad,
        None => Hands::Keyboard,
    }
}

/// Down for good: why, and when the sim resets it.
fn down(c: &SimCore, left: f32) -> String {
    let why = match c.domain.state.phase {
        Phase::Crashed => format!("CRASHED: {}", c.domain.state.crash_reason),
        _ => "UPSIDE DOWN".into(),
    };
    format!("{why}\nReset in {:.0} s (R: reset now)", left.ceil())
}

#[allow(clippy::too_many_arguments)]
pub fn update_hud(
    time: Res<Time>,
    sim: Res<SharedSim>,
    input: Res<PilotInput>,
    cam: Res<CamState>,
    settings: Res<RenderSettings>,
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    render_scale: Res<crate::camera::RenderScale>,
    sound: Res<visualization_sound::Sound>,
    mut hud: ResMut<HudState>,
    mut texts: ParamSet<(
        Single<&mut Text, With<OsdText>>,
        Single<&mut Text, With<CenterText>>,
        Single<&mut Text, With<NoticeText>>,
        Single<(&mut Text, &mut Visibility), With<RawText>>,
    )>,
    mut help: Single<&mut Visibility, (With<HelpText>, Without<RawText>)>,
    mut readings: Query<&mut Visibility, (With<Reading>, Without<HelpText>, Without<RawText>)>,
    mut dots: Query<(&StickDot, &mut Node)>,
) {
    // With a gamepad or a radio active, HOME/H toggles the controller diagram instead.
    if input.has(Action::Help) && input.pad_view.is_none() && input.profile != Some(crate::input::Profile::Radio) {
        hud.show_help = !hud.show_help;
    }
    if input.has(Action::Dismiss) {
        hud.show_help = false;
    }
    **help = if hud.show_help { Visibility::Visible } else { Visibility::Hidden };

    let mut c = sim.0.lock().unwrap();
    // In the goggles is what Betaflight draws, and none of the sim's own.
    if input.has(Action::Readings) {
        hud.readings = !hud.readings;
    }
    let goggles = crate::osd::in_goggles(cam.mode, &c, hud.readings);
    for mut vis in &mut readings {
        vis.set_if_neq(if goggles { Visibility::Hidden } else { Visibility::Inherited });
    }
    let countdown = c.reset_countdown();
    hud.watch.update(&c);
    let s = &c.domain.state;
    let ground = surface::height(s.pos.x, s.pos.z);
    let agl = s.pos.y - ground;
    let (roll, pitch, heading) = physics::euler(s.rot);
    let gs = Vec3::new(s.vel.x, 0.0, s.vel.z).length();
    let dist = (s.pos - terrain::pilot_stand().pos).with_y(0.0).length();
    let soc = (1.0 - s.used_mah / c.params.battery_capacity_mah).max(0.0);
    let cell = s.voltage / c.params.battery_cells;
    let thr = if c.ap.enabled { c.domain.last_cmd.forward_throttle(&c.params) } else { c.domain.sticks.throttle };

    let beeper = c.params.betaflight.is_some() && input.radio_aux.is_some_and(|a| betaflight::beeper(a.ch8));
    let mode_line = if c.ap.enabled && c.domain.direct {
        format!(
            "DIRECT (J) | {} | {} rates | ArduPilot {} (watching only)",
            c.domain.mode.label(),
            if c.domain.high_rates { "high" } else { "low" },
            if c.ap.connected { "linked" } else { "waiting" }
        )
    } else if c.ap.enabled {
        // The real armed state and mode come from the ground station when it's connected;
        // the switches only say what the sticks are asking for.
        let actual = match c.ap.vehicle() {
            Some((armed, mode)) => format!("{mode} {} | ", if armed { "ARMED" } else { "disarmed" }),
            None => String::new(),
        };
        format!(
            "ARDUPILOT {} | {actual}mode sw (RC8): {} | {}",
            if c.ap.connected { "LINKED" } else { "WAITING" },
            c.mode_switch_name(),
            if c.arm_switch_is_on() { "ARM SW ON" } else { "arm sw off" }
        )
    } else if c.params.betaflight.is_some() {
        whoop_line(&c, beeper)
    } else {
        format!(
            "{} | {} rates | diff thrust {}",
            c.domain.mode.label(),
            if c.domain.high_rates { "high" } else { "low" },
            if c.domain.diff_thrust { "on" } else { "off" }
        )
    };
    let input_line = match input.profile {
        Some(Profile::Radio) => {
            format!("Radio: {}{}", input.source, if input.radio.calibrated { "" } else { " (uncalibrated: F2)" })
        }
        Some(Profile::Gamepad) => format!("Gamepad: {}", input.source),
        None => match serial_line(&c) {
            Some(true) => "Radio on its serial line".into(),
            Some(false) => "Keyboard (the radio is on its serial line, but sends no sticks)".into(),
            None => "Keyboard (connect TX15/gamepad any time)".into(),
        },
    };
    let render_line = format!(
        "{} {:.0}%{} | {:.0} fps",
        if settings.raytracing { "RAY TRACED (Solari)" } else { "raster" },
        render_scale.scale * 100.0,
        if render_scale.auto { " auto" } else { "" },
        diagnostics.get(&bevy::diagnostic::FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.smoothed()).unwrap_or(0.0)
    );
    let osd = format!(
        "{mode_line}\n{input_line}\nCAM {}{} | {}{}\n\
THR {:3.0}%   AS {:4.1} m/s   GS {:4.1} m/s\n\
ALT {:5.1} m  VS {:+4.1} m/s  DIST {:4.0} m\n\
ATT roll {:+4.0} deg  pitch {:+4.0} deg  hdg {:03.0} deg\n\
BAT {:5.2} V ({:.2} V/cell)  {:4.1} A  {:4.0} mAh  {:3.0}%\n\
WIND {:.1} m/s from {:03.0} deg  turb {:.0}%{}",
        cam.mode.label(),
        if cam.auto_zoom && cam.mode == crate::camera::CamMode::LineOfSight { " (auto-zoom)" } else { "" },
        render_line,
        if sound.on { "" } else { " | sound off" },
        thr * 100.0,
        s.airspeed,
        gs,
        agl,
        s.vel.y,
        dist,
        roll.to_degrees(),
        pitch.to_degrees(),
        wrap_deg(heading),
        s.voltage,
        cell,
        s.current,
        s.used_mah,
        soc * 100.0,
        c.domain.wind.speed,
        wrap_deg(c.domain.wind.from_dir),
        c.domain.wind.turbulence * 100.0,
        if c.ap.enabled { format!("\nSITL: {} | frames {}", c.ap.status, c.ap.packets) } else { String::new() },
    );
    **texts.p0() = Text::new(osd);

    let mut center = String::new();
    let game_says = c.domain.game.as_ref().and_then(|g| crate::games::centre_text(g, s.phase == Phase::Held));
    if let Some(w) = &input.wizard {
        center = w.message.clone();
    } else if c.domain.paused {
        center = "PAUSED (P)".into();
    } else if let Some(left) = countdown {
        center = down(&c, left);
    } else if let Some(said) = game_says {
        center = said;
    } else {
        match s.phase {
            Phase::Held if s.carry.is_some() => center = "Bringing it back to your hand...".into(),
            Phase::Held if c.launch_progress() > 0.0 => {
                center = format!("Launching... {}", "#".repeat((c.launch_progress() * 10.0) as usize));
            }
            // (The wind can stall a wing in the hand, too: that is no warning.)
            Phase::Held => {}
            _ => {
                let stalled = s.stalled.iter().take(4).filter(|&&x| x).count();
                if stalled >= 2 && s.airspeed > 1.0 {
                    center = "STALL".into();
                } else if stalled == 1 && s.airspeed > 1.0 {
                    center = "TIP STALL".into();
                } else if goggles {
                    // (Betaflight has its own warnings.)
                } else if cell < crate::sound::LOW_CELL && s.current > 1.0 {
                    center = "LOW BATTERY".into();
                } else if agl > 120.0 {
                    center = "ABOVE 120 m".into();
                } else if beeper {
                    center = "BEEPER".into();
                }
            }
        }
    }
    // Before the flight: the steps to take off. They go when the plane flies.
    let ready = matches!(s.phase, Phase::Held | Phase::Flying) && s.carry.is_none() && c.launch_progress() == 0.0;
    hud.steps_shown = ready
        && !hud.watch.flown
        && countdown.is_none()
        && c.may_launch()
        && !c.domain.paused
        && input.wizard.is_none();
    if hud.steps_shown {
        let hands = hands(&c, &input);
        let quiet = (c.uart_quiet && input.profile.is_none()).then_some(QUIET);
        hud.steps = takeoff::List::of(&c, &hud.watch, hands, quiet);
    }
    **texts.p1() = Text::new(center);

    if !input.notice.is_empty() && input.notice != hud.notice {
        hud.notice = input.notice.clone();
        hud.notice_timer = 5.0;
    }
    hud.notice_timer -= time.delta_secs();
    let notice = if hud.notice_timer > 0.0 { hud.notice.clone() } else { String::new() };
    **texts.p2() = Text::new(notice);

    {
        let mut raw = texts.p3();
        let (text, vis) = &mut *raw;
        **text = Text::new(input.raw_text.clone());
        **vis = if input.show_raw { Visibility::Visible } else { Visibility::Hidden };
    }

    // Stick gauges (always show transmitter mode 2 layout).
    let st = c.domain.sticks;
    for (d, mut node) in &mut dots {
        let (x, y) = if d.0 == 0 { (st.yaw, st.throttle * 2.0 - 1.0) } else { (st.roll, -st.pitch) };
        node.left = px(42.0 + x.clamp(-1.0, 1.0) * 42.0);
        node.top = px(42.0 - y.clamp(-1.0, 1.0) * 42.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betaflight_sitl;

    /// The whoop's HUD says the mode, whether it is armed and the beeper.
    #[test]
    fn the_whoops_hud_says_its_mode_arming_and_beeper() {
        let mut c = SimCore::new((simulation_aircraft::find("air65").unwrap().params)(), vec![], false, 9002);
        assert_eq!(whoop_line(&c, false), "ANGLE | DISARMED | high rates");
        c.set_arm_switch(true);
        assert_eq!(whoop_line(&c, true), "ANGLE | ARMED | high rates | BEEPER");
        c.set_turtle_switch(true);
        assert_eq!(whoop_line(&c, false), "ANGLE | ARMED | high rates | TURTLE");
    }

    /// On the real Betaflight the HUD says so.
    #[test]
    fn the_hud_says_that_betaflight_flies() {
        let mut c = SimCore::new((simulation_aircraft::find("air65").unwrap().params)(), vec![], false, 9002);
        c.whoop_link = Some(Default::default());
        assert_eq!(whoop_line(&c, false), "ANGLE | DISARMED | waiting for Betaflight");
        let report = |refuses| betaflight_sitl::Report { armed: false, mode: crate::sim::FlightMode::Horizon, refuses };
        c.whoop_reports(report(1 << 8));
        assert_eq!(whoop_line(&c, false), "HORIZON | DISARMED | Betaflight");
    }

    /// The HUD counts down to the reset.
    #[test]
    fn the_hud_counts_down_to_the_reset() {
        let mut c = SimCore::new((simulation_aircraft::find("air65").unwrap().params)(), vec![], false, 9002);
        (c.domain.state.phase, c.domain.state.crash_reason) = (Phase::Crashed, "Hit a tree".into());
        assert_eq!(down(&c, 19.2), "CRASHED: Hit a tree\nReset in 20 s (R: reset now)");
    }

    /// A radio plugged in as a serial port that sends no channels is not a missing radio.
    #[test]
    fn a_quiet_serial_line_is_told_from_no_radio() {
        let mut c = SimCore::new((simulation_aircraft::find("air65").unwrap().params)(), vec![], false, 9002);
        assert_eq!(serial_line(&c), None);
        c.uart_quiet = true;
        assert_eq!(serial_line(&c), Some(false));
        c.uart_quiet = false;
        c.uart_rc = Some([1000; 16]);
        assert_eq!(serial_line(&c), Some(true));
        c.uart_rc = Some(aviation_computer::FlightComputer::new().channels(0.0));
        assert_eq!(serial_line(&c), Some(false), "lost");
        c.uart_stand_in = true;
        assert_eq!(serial_line(&c), None, "the tests' stand-in is the keyboard");
    }
}

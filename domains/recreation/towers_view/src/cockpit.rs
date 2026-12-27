//! The cockpit: `towers_view --fly blue:2` takes the seat of one drone as its pilot
//! (`Join::Unit`), shows that drone's nose camera full screen with a small HUD, and sends the
//! pilot's sticks to the server.
//!
//! The picture is made from what the drone's seat is told (`Mission`): the drone's own place and
//! attitude, and the enemy drones its camera sees. No other drone is drawn in 3D, and the truth is
//! not read. While the drone is in contact, the mission brings the map of the team, and a panel at
//! the bottom right draws it (north up): the towers in the colour of their holder, the team's drones
//! (the pilot's own in white) and the enemy drones the team sees. Out of contact it is blank and
//! reads NO LINK. The HUD shows the speed, the height, the battery, whether the drone
//! is in contact, and the mission: the commander's order and queue, and the tower's name with its
//! bearing and distance.
//!
//! The sticks are read as the sim reads them (`visualization_pads::input`): the same keys (W / S
//! pitch, A / D roll, or the arrows; Q / E yaw; Shift / Ctrl throttle, 1 to 5 set it, 0 cuts it),
//! the same gamepad mapping (mode 2, the left stick moves the throttle, ZL cuts it, ZR opens it),
//! and the radio as `controls.cfg` has it (F2 learns it, as in the sim). A radio wins over a
//! gamepad, and a controller's sticks add to the keys.

use crate::serial::{self, Radio, State};
use bevy::prelude::*;
use recreation_towers::seat::{Join, Mission, Sticks};
use recreation_towers::{Class, Order, Team};
use recreation_towers_ground::pilot::target_text;
use recreation_towers_ground::seat::{Seat, Status};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use visualization_engine::camera::{CamMode, CamState};
use visualization_engine::{EngineSet, Pose, Scene};
use visualization_pads::input::{Action, InputPlugin, InputSet, PilotInput, Sticks as InputSticks};
use visualization_sound::{Props, Sound, SoundPlugin};

/// The sticks are sent this often (Hz): the server gives the drone back after 2 s without them.
const SEND_HZ: f32 = 30.0;
/// The pilot's own plane is in this slot of the scene, and the engine's FPV camera follows it.
const OWN_SLOT: usize = 0;

/// The drone to fly: its team and its number in the team, from 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fly {
    pub team: Team,
    pub drone: usize,
}

/// `blue:2` is the second Blue drone: the team, a colon, and the drone's number from 1, as the
/// game's names say it (Blue2).
pub fn parse(s: &str) -> Result<Fly, String> {
    let bad = || format!("--fly takes a team and a drone, like blue:2 (the second Blue drone), not {s:?}");
    let (team, drone) = s.split_once(':').ok_or_else(bad)?;
    let team = match team.to_lowercase().as_str() {
        "blue" => Team::Blue,
        "red" => Team::Red,
        _ => return Err(bad()),
    };
    let drone: usize = drone.parse().map_err(|_| bad())?;
    if drone == 0 {
        return Err(bad());
    }
    Ok(Fly { team, drone: drone - 1 })
}

#[derive(Resource)]
struct Cockpit {
    seat: Arc<Seat>,
    fly: Fly,
    /// What the drone is.
    class: Class,
    /// The sticks as the pilot holds them now, sent 30 times a second by a thread of its own.
    sticks: Arc<Mutex<Sticks>>,
}

#[derive(Component)]
struct Readout;
#[derive(Component)]
struct MissionText;
#[derive(Component)]
struct Notice;
/// The title of the team map: TEAM MAP, or NO LINK when it is blank.
#[derive(Component)]
struct MapTitle;
/// One of the marks on the team map, by its place in the pool.
#[derive(Component)]
struct MapMark(usize);

pub fn plugin(app: &mut App, fly: Fly, class: Class, server: &str, radio: Option<String>) {
    let seat = Seat::connect(server, Join::Unit { team: fly.team, drone: fly.drone });
    let sticks = Arc::new(Mutex::new(Sticks::CENTRED));
    {
        let (seat, sticks) = (seat.clone(), sticks.clone());
        std::thread::spawn(move || {
            while !seat.stopped() {
                let s = *sticks.lock().unwrap();
                seat.sticks(s);
                std::thread::sleep(Duration::from_secs_f32(1.0 / SEND_HZ));
            }
        });
    }
    let on_line = Radio::default();
    if let Some(device) = radio {
        let seat = seat.clone();
        serial::serve(device, on_line.clone(), move || seat.state().mission.clone());
    }
    app.insert_resource(on_line);
    app.insert_resource(visualization_pads::GcPads::new(std::env::args().any(|a| a == "--debug-input")))
        .add_plugins((InputPlugin, SoundPlugin { own: Props::named(class.aircraft()), ..default() }))
        .insert_resource(Cockpit { seat, fly, class, sticks })
        .add_systems(Startup, (look_through_the_nose, hud, map_panel))
        .add_systems(
            Update,
            (
                log_frames,
                read_sticks.after(InputSet),
                switch_sound.after(InputSet),
                show_controls.after(read_sticks),
                publish.before(EngineSet::Draw),
                show,
                show_map,
            ),
        );
}

/// Every five seconds, the mean frame time of the cockpit (in the log, with `RUST_LOG=info`).
fn log_frames(time: Res<Time<Real>>, cockpit: Res<Cockpit>, mut acc: Local<(f32, u32, Option<f32>, u32)>) {
    acc.0 += time.delta_secs();
    acc.1 += 1;
    // How often the drone's state changes: the picture can move no oftener than that.
    let t = cockpit.seat.state().mission.as_ref().map(|m| m.time);
    if t != acc.2 {
        acc.3 += 1;
        acc.2 = t;
    }
    if acc.0 >= 5.0 {
        info!(
            "cockpit: {:.1} ms a frame ({:.0} fps), the drone's state {:.0} times a second",
            acc.0 / acc.1 as f32 * 1e3,
            acc.1 as f32 / acc.0,
            acc.3 as f32 / acc.0
        );
        acc.0 = 0.0;
        acc.1 = 0;
        acc.3 = 0;
    }
}

/// The engine's FPV camera is a nose camera, on the plane in the first slot.
fn look_through_the_nose(mut cs: ResMut<CamState>) {
    cs.mode = CamMode::Fpv;
}

/// How a drone's body sits in the view's world, from the quaternion the drone reports.
fn attitude(q: [f32; 4]) -> Quat {
    let q = Quat::from_xyzw(q[0], q[1], q[2], q[3]);
    if q.length_squared() > 0.5 { q.normalize() } else { Quat::IDENTITY }
}

/// How fast the drone's props turn: its seat is not told, so by the throttle stick.
fn spool(throttle: f32) -> f32 {
    0.35 + 0.5 * throttle.clamp(0.0, 1.0)
}

/// The scene: the drone itself in the first slot, and the enemy drones its camera sees in the slots
/// of the other team's liveries. Nothing else: a pilot sees what the drone sees.
fn publish(
    cockpit: Res<Cockpit>,
    mut scene: ResMut<Scene>,
    mut sound: ResMut<Sound>,
    mut seen: Local<Option<(f32, std::time::Instant)>>,
) {
    scene.vehicles.fill(None);
    sound.props[OWN_SLOT] = Props::named(cockpit.class.aircraft());
    let Some(m) = cockpit.seat.state().mission.clone() else { return };
    // The state comes about 25 times a second: between two, the drone goes on at its speed.
    if seen.is_none_or(|(t, _)| t != m.time) {
        *seen = Some((m.time, std::time::Instant::now()));
    }
    let age = seen.map_or(0.0, |(_, at)| at.elapsed().as_secs_f32()).min(0.15);
    let ahead = Vec3::new(m.vel.y, 0.0, -m.vel.x) * age;
    // The game's heights are above the ground under the drone.
    let to_world = |at: glam::Vec2, alt: f32| {
        Vec3::new(at.y, visualization_engine::terrain::ground_height(at.y, -at.x) + alt, -at.x)
    };
    let own = Pose {
        pos: to_world(m.obs.at, m.obs.alt) + ahead,
        rot: attitude(m.attitude),
        spool: vec![spool(cockpit.sticks.lock().unwrap().throttle); 3],
        tilt: vec![0.0, 0.0, 0.0],
        ..default()
    };
    scene.vehicles[OWN_SLOT] = Some(own);
    // The Red drones of a Blue pilot are in the slots from 5, the Blue drones of a Red pilot from 1
    // (the liveries of the view: Blue's first, then Red's).
    let first = if cockpit.fly.team == Team::Blue { 5 } else { 1 };
    for (k, e) in m.obs.enemies.iter().enumerate() {
        if let Some(slot) = scene.vehicles.get_mut(first + k) {
            sound.props[first + k] = Props::named(e.class.aircraft());
            let (spool, tilt) = match e.class {
                recreation_towers::Class::Light => (vec![0.6; 4], vec![]),
                _ => (vec![0.6; 3], vec![0.0, 0.0, 0.0]),
            };
            *slot = Some(Pose { pos: to_world(m.obs.at + e.offset, e.alt), spool, tilt, ..default() });
        }
    }
}

// ---- the sticks ----

/// The seat's sticks from the pilot's input, which is the sim's: the same keys, the same
/// `controls.cfg` (the radio the F2 wizard learnt) and the same gamepad mapping.
pub fn seat_sticks(s: InputSticks) -> Sticks {
    Sticks { roll: s.roll, pitch: s.pitch, throttle: s.throttle, yaw: s.yaw }.clamped()
}

fn read_sticks(mut input: ResMut<PilotInput>, cockpit: Res<Cockpit>, radio: Res<Radio>) {
    if let State::Sticks([roll, pitch, throttle, yaw]) = *radio.0.lock().unwrap() {
        input.sticks = InputSticks { roll, pitch, throttle, yaw };
    }
    *cockpit.sticks.lock().unwrap() = seat_sticks(input.sticks);
}

/// O turns the sound off and on, as in the sim.
fn switch_sound(mut input: ResMut<PilotInput>, mut sound: ResMut<Sound>) {
    if input.has(Action::Sound) {
        sound.on = !sound.on;
        input.notice = if sound.on { "Sound on" } else { "Sound off (O)" }.into();
    }
}

// ---- the HUD ----

fn hud(mut commands: Commands) {
    let font = |s: f32| TextFont { font_size: FontSize::Px(s), ..default() };
    let panel = BackgroundColor(Color::srgba(0.03, 0.05, 0.08, 0.6));
    let text = Color::srgb(0.85, 0.95, 0.85);
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(10.0),
            left: px(10.0),
            padding: px(8.0).all(),
            ..default()
        },
        panel,
        children![(Readout, Text::default(), font(18.0), TextColor(text))],
    ));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(10.0),
            right: px(10.0),
            max_width: px(440.0),
            padding: px(8.0).all(),
            ..default()
        },
        panel,
        children![(MissionText, Text::default(), font(16.0), TextColor(text))],
    ));
    commands.spawn((
        Notice,
        Text::default(),
        font(14.0),
        TextColor(Color::srgb(0.7, 0.75, 0.8)),
        Node { position_type: PositionType::Absolute, bottom: px(12.0), left: px(12.0), ..default() },
    ));
}

/// The bottom line: what flies the drone (the keys, a gamepad or a radio) and the throttle, then
/// the radio wizard's step or the last notice, else the keys.
pub fn controls_text(input: &PilotInput, radio: State) -> String {
    let source = match radio {
        State::Sticks(_) => "Radio on its serial line",
        _ => &input.source,
    };
    let what = format!("{source}   THROTTLE {:.0} %", input.sticks.throttle * 100.0);
    let then = match &input.wizard {
        Some(w) => w.message.clone(),
        None if !input.notice.is_empty() => input.notice.clone(),
        None if radio == State::Silent => {
            "The radio sends no sticks: put the SIM001FC widget on a screen of its model. The keys fly.".into()
        }
        None => "W/S pitch   A/D roll   Q/E yaw   Shift/Ctrl throttle   O sound   F2 set up a radio".into(),
    };
    format!("{what}\n{then}")
}

fn show_controls(input: Res<PilotInput>, radio: Res<Radio>, mut notice: Query<&mut Text, With<Notice>>) {
    if let Ok(mut t) = notice.single_mut() {
        let text = controls_text(&input, *radio.0.lock().unwrap());
        if t.0 != text {
            t.0 = text;
        }
    }
}

/// The words of an order, as the mission says them.
fn order_text(m: &Mission, order: Order) -> String {
    let probe = Mission { order: Some(order), ..m.clone() };
    target_text(&probe).unwrap_or_else(|| "no order".into())
}

/// The readout: the drone's speed, height and heading, battery, and whether it is in contact.
pub fn readout(who: &str, m: &Mission) -> String {
    let speed = m.vel.length();
    let heading = m.vel.y.atan2(m.vel.x).to_degrees().rem_euclid(360.0);
    let battery = m.obs.battery.map_or("-".into(), |b| format!("{b:.0} s"));
    let contact = if m.in_contact { "IN CONTACT".to_string() } else { format!("OUT OF CONTACT {:.0} s", m.obs.silent) };
    format!(
        "{who}\nSPEED {:>3.0} m/s   HEIGHT {:>3.0} m   HEADING {heading:>3.0}\nBATTERY {battery}\n{contact}\nENEMIES IN SIGHT {}",
        speed,
        m.obs.alt,
        m.obs.enemies.len()
    )
}

/// The mission: the order with the tower's name, bearing and distance, then the queue.
pub fn mission_text(m: &Mission) -> String {
    let mut s = String::from("MISSION\n");
    match m.order {
        Some(order) => s += &format!("{}{}\n", order_text(m, order), if m.low { " (low)" } else { "" }),
        None => s += "no order\n",
    }
    for q in &m.queue {
        let when = match q.when {
            recreation_towers::When::Silent(after) => format!("if out of contact {after:.0} s"),
            recreation_towers::When::Done => "when done".to_string(),
            recreation_towers::When::Battery(left) => format!("when the battery is down to {left:.0} s"),
        };
        s += &format!("THEN {when}: {}\n", order_text(m, q.order));
    }
    if !m.in_contact {
        s += "(the radio does not reach: this is the last order that did)\n";
    }
    if let Some(o) = m.outcome {
        s += &format!("GAME OVER: {o:?}\n");
    }
    s
}

fn show(
    cockpit: Res<Cockpit>,
    mut readout_text: Query<&mut Text, (With<Readout>, Without<MissionText>)>,
    mut mission_box: Query<&mut Text, (With<MissionText>, Without<Readout>)>,
) {
    let (status, mission) = {
        let s = cockpit.seat.state();
        (s.status.clone(), s.mission.clone())
    };
    let who = format!("{}{}", if cockpit.fly.team == Team::Blue { "BLUE" } else { "RED" }, cockpit.fly.drone + 1);
    let (left, right) = match (&status, &mission) {
        (Status::Refused(why), _) => (format!("{who}\nREFUSED: {why}"), String::new()),
        (_, Some(m)) => (readout(&who, m), mission_text(m)),
        (Status::Seated(_), None) => (format!("{who}\nWAITING FOR THE DRONE"), String::new()),
        _ => (format!("{who}\nCONNECTING TO THE GAME SERVER..."), String::new()),
    };
    if let Ok(mut t) = readout_text.single_mut() {
        *t = Text::new(left);
    }
    if let Ok(mut t) = mission_box.single_mut() {
        *t = Text::new(right);
    }
}

// ---- the team map ----

/// The side of the team map on the screen (px).
const MAP_SIZE: f32 = 220.0;
/// The field the team map shows: this many metres from the centre each way.
/// How far the team map reaches from the middle of the field (m): to just past its edge.
pub fn map_half(rules: &recreation_towers::Rules) -> f32 {
    rules.field_radius + 50.0
}
/// Marks in the pool: the towers and both teams' drones fit.
const MAP_MARKS: usize = 32;

const BLUE: [f32; 3] = [0.25, 0.6, 1.0];
const RED: [f32; 3] = [1.0, 0.3, 0.25];
const GREY: [f32; 3] = [0.6, 0.6, 0.6];
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MarkKind {
    Tower,
    /// The pilot's own drone.
    Me,
    /// The other drones of the team.
    Team,
    /// An enemy drone that the team sees.
    Enemy,
}

/// A mark on the team map: where it is (px from the map's top left), what it is, its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub x: f32,
    pub y: f32,
    pub kind: MarkKind,
    pub colour: [f32; 3],
    pub label: String,
}

fn team_colour(t: Team) -> [f32; 3] {
    if t == Team::Blue { BLUE } else { RED }
}

/// What the corner of the cockpit says over the team map.
pub fn map_title(m: &Mission) -> &'static str {
    if m.map.is_some() { "TEAM MAP" } else { "NO LINK" }
}

/// The marks of the team map on a square of `size` px that reaches `half` m from the middle, north
/// up: the towers the team has found in the colour of the team that holds them as the team knows
/// it, the team's drones (the pilot's own apart), and the enemy drones the team sees. None when the
/// map did not come (out of contact).
pub fn map_marks(m: &Mission, size: f32, half: f32) -> Vec<Mark> {
    let Some(map) = &m.map else { return vec![] };
    let scale = size / (2.0 * half);
    let place = |at: Vec2| {
        // The field is (north, east): north is up, east is right.
        let x = ((at.y + half) * scale).clamp(0.0, size);
        let y = ((half - at.x) * scale).clamp(0.0, size);
        (x, y)
    };
    let mut marks = vec![];
    for t in map.towers.iter().filter(|t| t.found) {
        let (x, y) = place(t.at);
        let colour = t.holder.map_or(GREY, team_colour);
        marks.push(Mark { x, y, kind: MarkKind::Tower, colour, label: t.name.clone() });
    }
    for d in map.drones.iter().filter(|d| d.phase != recreation_towers::Phase::Down) {
        let (x, y) = place(d.at);
        let (kind, colour) =
            if d.k == m.drone { (MarkKind::Me, WHITE) } else { (MarkKind::Team, team_colour(map.team)) };
        marks.push(Mark { x, y, kind, colour, label: format!("{}", d.k + 1) });
    }
    for e in map.enemies.iter().filter(|e| e.seen) {
        let (x, y) = place(e.at);
        let colour = team_colour(map.team.other());
        marks.push(Mark { x, y, kind: MarkKind::Enemy, colour, label: format!("{}", e.k + 1) });
    }
    marks
}

fn map_panel(mut commands: Commands) {
    let font = TextFont { font_size: FontSize::Px(13.0), ..default() };
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(36.0),
                right: px(10.0),
                width: px(MAP_SIZE),
                height: px(MAP_SIZE),
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.05, 0.08, 0.7)),
        ))
        .with_children(|p| {
            p.spawn((
                MapTitle,
                Text::new("NO LINK"),
                font,
                TextColor(Color::srgb(0.85, 0.95, 0.85)),
                Node { position_type: PositionType::Absolute, top: px(4.0), left: px(6.0), ..default() },
            ));
            for i in 0..MAP_MARKS {
                p.spawn((
                    MapMark(i),
                    Node { position_type: PositionType::Absolute, ..default() },
                    BackgroundColor(Color::NONE),
                    Visibility::Hidden,
                ));
            }
        });
}

fn show_map(
    cockpit: Res<Cockpit>,
    mut title: Query<&mut Text, With<MapTitle>>,
    mut marks: Query<(&MapMark, &mut Node, &mut BackgroundColor, &mut Visibility)>,
) {
    let state = cockpit.seat.state();
    let half = map_half(&state.rules.unwrap_or_default());
    let (words, shown) = match &state.mission {
        Some(m) => (map_title(m), map_marks(m, MAP_SIZE, half)),
        None => ("NO LINK", vec![]),
    };
    if let Ok(mut t) = title.single_mut() {
        *t = Text::new(words);
    }
    for (MapMark(i), mut node, mut bg, mut vis) in &mut marks {
        let Some(mark) = shown.get(*i) else {
            *vis = Visibility::Hidden;
            continue;
        };
        // Towers are rings, drones dots; the pilot's own drone is the largest dot.
        let side = match mark.kind {
            MarkKind::Tower => 12.0,
            MarkKind::Me => 9.0,
            MarkKind::Team | MarkKind::Enemy => 6.0,
        };
        node.width = px(side);
        node.height = px(side);
        node.left = px(mark.x - side / 2.0);
        node.top = px(mark.y - side / 2.0);
        let [r, g, b] = mark.colour;
        let alpha = if mark.kind == MarkKind::Tower { 0.45 } else { 1.0 };
        *bg = BackgroundColor(Color::srgba(r, g, b, alpha));
        *vis = Visibility::Inherited;
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use glam::Vec2;
    use recreation_towers::{EdgeObs, Queued};

    #[test]
    fn fly_takes_a_team_and_a_drone_from_one() {
        assert_eq!(parse("blue:2"), Ok(Fly { team: Team::Blue, drone: 1 }));
        assert_eq!(parse("Red:1"), Ok(Fly { team: Team::Red, drone: 0 }));
        for bad in ["blue", "blue:0", "green:1", "blue:x", ":2"] {
            assert!(parse(bad).unwrap_err().contains("blue:2"), "{bad}");
        }
    }

    /// The cockpit's stick reading on its own, with a gamepad that holds `left` and `right`, run for
    /// `secs` in steps of a tenth of a second. The seat goes nowhere (no server).
    // GcPads has private fields on macOS (the HID reader), so it can't be built in one literal
    // there; on Linux clippy would ask for one.
    #[allow(clippy::field_reassign_with_default)]
    fn fly_the_pad(left: Vec2, right: Vec2, secs: f32) -> Sticks {
        use bevy::time::TimeUpdateStrategy;
        let mut app = App::new();
        app.add_plugins(bevy::time::TimePlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)))
            .add_message::<bevy::input::gamepad::RawGamepadEvent>()
            .init_resource::<ButtonInput<KeyCode>>();
        let mut pads = visualization_pads::GcPads::default();
        pads.pad = Some(visualization_pads::PadSnapshot {
            name: "Pro Controller".into(),
            left: bevy::math::Vec2::new(left.x, left.y),
            right: bevy::math::Vec2::new(right.x, right.y),
            ..default()
        });
        let seat = Seat::connect("127.0.0.1:1", Join::Unit { team: Team::Blue, drone: 1 });
        let sticks = Arc::new(Mutex::new(Sticks::CENTRED));
        app.insert_resource(pads)
            .init_resource::<Radio>()
            .insert_resource(PilotInput::load())
            .insert_resource(Cockpit {
                seat,
                fly: Fly { team: Team::Blue, drone: 1 },
                class: Class::Standard,
                sticks: sticks.clone(),
            })
            .add_systems(Update, (visualization_pads::input::read_input, read_sticks).chain());
        for _ in 0..=(secs * 10.0).round() as usize {
            app.update();
        }
        *sticks.lock().unwrap()
    }

    #[test]
    fn the_bottom_line_says_what_flies_the_drone_and_where_the_throttle_is() {
        let mut input = PilotInput::load();
        input.source = "Pro Controller".into();
        input.sticks.throttle = 0.42;
        let t = controls_text(&input, State::NoRadio);
        assert!(t.contains("Pro Controller") && t.contains("THROTTLE 42 %"), "{t}");
        assert!(t.contains("F2"), "says how to set up a radio: {t}");
        input.notice = "Radio calibrated and saved".into();
        assert!(controls_text(&input, State::NoRadio).contains("Radio calibrated and saved"));
        input.notice.clear();
        assert!(controls_text(&input, State::Silent).contains("SIM001FC"));
        assert!(controls_text(&input, State::Sticks([0.0; 4])).starts_with("Radio on its serial line"));
    }

    #[test]
    fn a_gamepads_throttle_stick_alone_opens_the_throttle() {
        // Mode 2: the left stick held up, nothing else touched. As in the sim, the throttle starts
        // shut and the stick moves it by degrees.
        let s = fly_the_pad(Vec2::new(0.0, 1.0), Vec2::ZERO, 0.5);
        assert!(s.throttle > 0.2 && s.throttle < 0.6, "half a second of left stick up: part open, not {}", s.throttle);
        let s = fly_the_pad(Vec2::new(0.0, 1.0), Vec2::ZERO, 2.0);
        assert!(s.throttle > 0.99, "two seconds of left stick up: open, not {}", s.throttle);
        assert_eq!((s.roll, s.pitch, s.yaw), (0.0, 0.0, 0.0), "the other sticks stay in the middle");
    }

    pub fn mission(order: Option<Order>) -> Mission {
        Mission {
            drone: 1,
            order,
            low: false,
            queue: vec![Queued::silent(10.0, Order::Home)],
            in_contact: true,
            obs: EdgeObs {
                at: Vec2::ZERO,
                alt: 58.4,
                enemies: vec![],
                towers: vec![],
                battery: Some(190.0),
                silent: 0.0,
            },
            vel: Vec2::new(0.0, 21.0),
            attitude: [0.0, 0.0, 0.0, 1.0],
            towers: vec![("west".into(), Vec2::new(0.0, -300.0))],
            time: 12.0,
            time_left: 588.0,
            outcome: None,
            map: None,
        }
    }

    #[test]
    fn the_hud_says_the_speed_the_height_the_contact_and_the_mission() {
        let m = mission(Some(Order::Take(0)));
        let r = readout("BLUE2", &m);
        assert!(r.contains("SPEED  21 m/s") && r.contains("HEIGHT  58 m") && r.contains("HEADING  90"), "{r}");
        assert!(r.contains("BATTERY 190 s") && r.contains("IN CONTACT"), "{r}");
        let t = mission_text(&m);
        assert!(t.contains("take the west tower, 300 m at 270 degrees"), "{t}");
        assert!(t.contains("THEN if out of contact 10 s: go home"), "{t}");
        let dark = Mission { in_contact: false, obs: EdgeObs { silent: 14.0, ..m.obs.clone() }, ..m };
        assert!(readout("BLUE2", &dark).contains("OUT OF CONTACT 14 s"));
        assert!(mission_text(&dark).contains("last order that did"));
    }

    #[test]
    fn out_of_contact_the_team_map_is_blank_and_says_no_link() {
        let m = mission(Some(Order::Take(0)));
        assert_eq!(map_marks(&m, 200.0, map_half(&recreation_towers::Rules::default())), vec![]);
        assert_eq!(map_title(&m), "NO LINK");
    }

    #[test]
    fn in_contact_the_team_map_shows_the_towers_the_team_and_the_enemies_it_sees() {
        let mut g = recreation_towers::Game::new(recreation_towers::Rules::default());
        let blue_home = g.tower("Blue home");
        g.towers[blue_home].holder = Some(Team::Blue);
        // A Red drone that Blue sees, near the centre.
        let red = g.drone(Team::Red, 0);
        (g.drones[red].at, g.drones[red].alt) = (Vec2::new(40.0, 0.0), 50.0);
        g.drones[red].phase = recreation_towers::Phase::Flying;
        let blue = g.drone(Team::Blue, 0);
        (g.drones[blue].at, g.drones[blue].alt) = (Vec2::new(-20.0, 0.0), 50.0);
        g.drones[blue].phase = recreation_towers::Phase::Flying;
        g.look();
        let m = Mission { map: Some(g.view(Team::Blue)), ..mission(None) };
        assert_eq!(map_title(&m), "TEAM MAP");
        let marks = map_marks(&m, 200.0, map_half(&recreation_towers::Rules::default()));
        let of = |k: MarkKind| marks.iter().filter(|x| x.kind == k).count();
        assert_eq!(of(MarkKind::Tower), 5);
        // The pilot's own drone (the second Blue) is marked apart from the rest of the team.
        assert_eq!(of(MarkKind::Me), 1);
        assert_eq!(of(MarkKind::Team), g.rules.drones - 1);
        let seen = g.view(Team::Blue).enemies.iter().filter(|e| e.seen).count();
        assert!(seen >= 1);
        assert_eq!(of(MarkKind::Enemy), seen);
        // North is up: the Blue home tower is below the middle; and it is Blue's colour.
        let home = marks.iter().find(|x| x.kind == MarkKind::Tower && x.label == "Blue home").unwrap();
        assert!(home.y > 100.0 && (home.x - 100.0).abs() < 1.0, "{home:?}");
        assert_eq!(home.colour, BLUE);
        let west = marks.iter().find(|x| x.label == "west").unwrap();
        assert!(west.x < 100.0, "the west tower is left of the middle: {west:?}");
        assert!(marks.iter().all(|x| (0.0..=200.0).contains(&x.x) && (0.0..=200.0).contains(&x.y)));
    }

    #[test]
    fn in_the_alpine_valley_the_team_map_reaches_the_edge_of_the_field_and_shows_only_the_towers_found() {
        // The Alpine Valley's field, on the valley's game (this test's world is the valley's).
        let alpine = recreation_towers::Rules::alpine();
        let mut g = recreation_towers::Game::new(recreation_towers::Rules::default());
        let blue = g.drone(Team::Blue, 1);
        (g.drones[blue].at, g.drones[blue].alt) = (Vec2::new(-1100.0, 0.0), 50.0);
        g.drones[blue].phase = recreation_towers::Phase::Flying;
        g.look();
        let mut view = g.view(Team::Blue);
        view.towers[2].found = false;
        let m = Mission { map: Some(view), ..mission(None) };
        let marks = map_marks(&m, 200.0, map_half(&alpine));
        assert_eq!(marks.iter().filter(|x| x.kind == MarkKind::Tower).count(), g.towers.len() - 1);
        let me = marks.iter().find(|x| x.kind == MarkKind::Me).unwrap();
        assert!(me.y > 150.0 && me.y < 199.0, "1100 m south is near the bottom, not off the map: {me:?}");
    }
}

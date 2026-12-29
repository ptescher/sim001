//! The steps to take off, in the middle of the HUD, with pictures: the radio or the gamepad with the
//! next control lit, or the keys to press (never the whole keyboard).

use crate::SharedSim;
use crate::hud::HudState;
use crate::pad_overlay::{self, ButtonVis, PadOverlayState};
use crate::radio_overlay::RadioOverlayState;
use crate::takeoff::{Control, Hands, Level, List};
use crate::theme::{P, alpha, color, geometry};
use bevy::input::gamepad::GamepadButton;
use bevy::prelude::*;

const BODY: Color = color(P.bezel);
const PART: Color = color(P.bezel_edge);
const EDGE: Color = color(P.muted);
const LIT: Color = color(P.caution);
const TEXT: Color = color(P.text);
const MUTED: Color = color(P.muted);

/// The radio's picture, in the pixels it is laid out in.
const RADIO: Vec2 = Vec2::new(325.0, 318.0);
const WELL: f32 = 88.0;
const KNOB: f32 = 26.0;
/// The gamepad's picture (see `pad_overlay::pad_shapes`).
const PAD_FROM: Vec2 = Vec2::new(250.0, 46.0);
const PAD: Vec2 = Vec2::new(400.0, 334.0);
const PAD_SCALE: f32 = 0.8;

#[derive(Component)]
pub struct TakeoffPanel;
/// The picture of the radio or the gamepad.
#[derive(Component)]
pub struct Picture(#[cfg_attr(not(test), expect(dead_code, reason = "for the tests"))] pub Hands);
/// A key cap, and what is on it.
#[derive(Component)]
pub struct KeyCap(#[cfg_attr(not(test), expect(dead_code, reason = "for the tests"))] pub &'static str);
/// The part of the radio that the next step moves. It pulses.
#[derive(Component)]
pub struct Lit(#[cfg_attr(not(test), expect(dead_code, reason = "for the tests"))] pub Control);
/// An arrow that shows which way it goes.
#[derive(Component)]
pub struct Arrow;
/// The knob of a gimbal of the radio (0 = left, 1 = right).
#[derive(Component)]
pub struct RadioKnob(u8);

/// What the panel was built for: it is built again when that changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    list: List,
    picture: bool,
    /// The radio's switches SA and SC are on, and its button SE is in. (The whoop's radio arms with SA.)
    sa: bool,
    sc: bool,
    se: bool,
}

pub fn spawn_takeoff_panel(commands: &mut Commands) {
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: percent(36.0),
            left: percent(0.0),
            right: percent(0.0),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_child((
            TakeoffPanel,
            Node {
                padding: px(14.0).all(),
                column_gap: px(22.0),
                align_items: AlignItems::Center,
                border: px(1.0).all(),
                border_radius: BorderRadius::all(px(geometry::PANEL_RADIUS)),
                ..default()
            },
            BackgroundColor(alpha(P.screen, 0.86)),
            BorderColor::all(alpha(P.bezel_edge, 0.9)),
            Visibility::Hidden,
        ));
}

#[allow(clippy::too_many_arguments)]
pub fn update_takeoff_panel(
    mut commands: Commands,
    time: Res<Time<Real>>,
    sim: Res<SharedSim>,
    hud: Res<HudState>,
    pad: Res<PadOverlayState>,
    radio: Res<RadioOverlayState>,
    mut drawn: Local<Option<Drawn>>,
    mut panel: Single<(Entity, &mut Visibility), With<TakeoffPanel>>,
    mut knobs: Query<(&RadioKnob, &mut Node)>,
    mut lit: Query<&mut BackgroundColor, With<Lit>>,
    mut buttons: Query<(&ButtonVis, &mut BackgroundColor), Without<Lit>>,
) {
    let (entity, visible) = &mut *panel;
    visible.set_if_neq(if hud.steps_shown { Visibility::Inherited } else { Visibility::Hidden });
    if !hud.steps_shown {
        return;
    }
    let (sticks, sa, sc, se) = {
        let c = sim.0.lock().unwrap();
        let whoop = c.params.betaflight.is_some();
        (c.domain.sticks, whoop && c.domain.arm_switch, whoop && c.domain.turtle, !whoop && c.arm_switch_is_on())
    };
    // The whole diagram of the controller (H, HOME) has the room of the picture.
    let diagram = match hud.steps.hands {
        Hands::Keyboard => false,
        Hands::Gamepad => pad.visible,
        Hands::Radio => radio.visible,
    };
    let want = Drawn { list: hud.steps.clone(), picture: !diagram, sa, sc, se };
    if drawn.as_ref() != Some(&want) {
        commands.entity(*entity).despawn_related::<Children>();
        let parts = build(&mut commands, &want);
        commands.entity(*entity).add_children(&parts);
        *drawn = Some(want);
    }

    for (k, mut node) in &mut knobs {
        // Mode 2: the left stick is throttle and rudder, the right one elevator and aileron.
        let (x, y) = if k.0 == 0 { (sticks.yaw, sticks.throttle * 2.0 - 1.0) } else { (sticks.roll, -sticks.pitch) };
        (node.left, node.top) = knob_at(x, y);
    }
    // Two pulses a second, between dim and bright.
    let bright = 0.725 + 0.275 * (time.elapsed_secs() * std::f32::consts::TAU * 1.2).sin();
    let pulse = BackgroundColor(LIT.mix(&PART, 1.0 - bright));
    for mut bg in &mut lit {
        *bg = pulse;
    }
    if let Some(Control::Pad(next)) = hud.steps.next() {
        for (b, mut bg) in &mut buttons {
            if b.0 == next && bg.0 != LIT {
                *bg = pulse;
            }
        }
    }
}

fn knob_at(x: f32, y: f32) -> (Val, Val) {
    let (mid, reach) = ((WELL - KNOB) / 2.0, (WELL - KNOB) / 2.0 - 5.0);
    (px(mid + x.clamp(-1.0, 1.0) * reach), px(mid - y.clamp(-1.0, 1.0) * reach))
}

fn font(size: f32) -> TextFont {
    TextFont { font_size: FontSize::Px(size), ..default() }
}

fn build(commands: &mut Commands, d: &Drawn) -> Vec<Entity> {
    let mut parts = vec![];
    if d.picture {
        match d.list.hands {
            Hands::Keyboard => {}
            Hands::Gamepad => {
                let size = PAD * PAD_SCALE;
                let shapes = pad_overlay::pad_shapes(commands, PAD_SCALE, PAD_FROM);
                parts.push(
                    commands
                        .spawn((Picture(Hands::Gamepad), Node { width: px(size.x), height: px(size.y), ..default() }))
                        .add_children(&shapes)
                        .id(),
                );
            }
            Hands::Radio => parts.push(radio(commands, d.list.next(), [d.sa, d.sc], d.se)),
        }
    }
    let mut rows = vec![];
    let line = |commands: &mut Commands, text: &str, size: f32, c: Color| {
        commands.spawn((Text::new(text), font(size), TextColor(c), Node { max_width: px(460.0), ..default() })).id()
    };
    if !d.list.note.is_empty() {
        rows.push(line(commands, &d.list.note, 17.0, LIT));
    }
    rows.push(line(commands, d.list.title, 15.0, MUTED));
    let next = d.list.steps.iter().position(|s| !s.done);
    for (i, s) in d.list.steps.iter().enumerate() {
        let now = next == Some(i);
        let ink = if now { TEXT } else { MUTED };
        let mark = commands
            .spawn((
                Node { width: px(24.0), ..default() },
                children![(
                    Text::new(if s.done { "OK".into() } else { format!("{}", i + 1) }),
                    font(16.0),
                    TextColor(if s.done { color(P.ok) } else { ink }),
                )],
            ))
            .id();
        let caps = caps(commands, s.control, now);
        let words = commands
            .spawn((
                Text::new(s.text.clone()),
                font(if now { 19.0 } else { 16.0 }),
                TextColor(ink),
                Node { max_width: px(330.0), flex_shrink: 1.0, ..default() },
            ))
            .id();
        rows.push(
            commands
                .spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: px(10.0),
                        padding: UiRect::axes(px(10.0), px(7.0)),
                        border: px(1.0).all(),
                        border_radius: BorderRadius::all(px(8.0)),
                        ..default()
                    },
                    BackgroundColor(if now { alpha(P.bezel, 0.9) } else { Color::NONE }),
                    BorderColor::all(if now { LIT } else { Color::NONE }),
                ))
                .add_children(&[mark, caps, words])
                .id(),
        );
    }
    parts.push(
        commands
            .spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(6.0), ..default() })
            .add_children(&rows)
            .id(),
    );
    parts
}

/// What to press or move, drawn small at the step: key caps, a button of the gamepad, or the name
/// that is printed on the radio.
fn caps(commands: &mut Commands, control: Control, now: bool) -> Entity {
    let ink = if now { TEXT } else { MUTED };
    let edge = if now { LIT } else { EDGE };
    let cap = |commands: &mut Commands, name: &str, key: bool, round: f32| {
        commands
            .spawn((
                Node {
                    min_width: px(34.0),
                    height: px(34.0),
                    padding: UiRect::axes(px(9.0), px(0.0)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    // A key is thick at the bottom.
                    border: UiRect { bottom: px(if key { 5.0 } else { 2.0 }), ..px(2.0).all() },
                    border_radius: BorderRadius::all(px(round)),
                    ..default()
                },
                BackgroundColor(PART),
                BorderColor::all(edge),
                children![(Text::new(name), font(15.0), TextColor(ink))],
            ))
            .id()
    };
    let parts = match control {
        Control::Keys(keys) => {
            let mut parts = vec![];
            for (i, &k) in keys.iter().enumerate() {
                if i > 0 {
                    parts.push(commands.spawn((Text::new("or"), font(14.0), TextColor(MUTED))).id());
                }
                let key = cap(commands, k, true, 6.0);
                commands.entity(key).insert(KeyCap(k));
                parts.push(key);
            }
            parts
        }
        Control::Pad(b) => {
            let (name, round) = match b {
                GamepadButton::LeftTrigger => ("L", 10.0),
                GamepadButton::RightTrigger => ("R", 10.0),
                GamepadButton::LeftTrigger2 => ("ZL", 10.0),
                GamepadButton::RightTrigger2 => ("ZR", 10.0),
                GamepadButton::DPadRight => (">", 6.0),
                _ => ("B", 17.0),
            };
            vec![cap(commands, name, false, round)]
        }
        // A stick, from above: the way it goes is in the picture.
        Control::Throttle(_) | Control::Side => {
            let stick = cap(commands, "", false, 17.0);
            let dot =
                Node { width: px(14.0), height: px(14.0), border_radius: BorderRadius::all(px(7.0)), ..default() };
            commands.entity(stick).with_child((dot, BackgroundColor(ink)));
            vec![stick]
        }
        Control::Sa(_) => vec![cap(commands, "SA", false, 6.0)],
        Control::Sc(_) => vec![cap(commands, "SC", false, 6.0)],
        Control::Se(_) => vec![cap(commands, "SE", false, 6.0)],
        Control::Mode(n) => vec![cap(commands, &n.to_string(), false, 17.0)],
    };
    commands
        .spawn(Node { align_items: AlignItems::Center, column_gap: px(6.0), flex_shrink: 0.0, ..default() })
        .add_children(&parts)
        .id()
}

/// A box with its middle at (x, y) of the radio's picture.
fn at(x: f32, y: f32, w: f32, h: f32, round: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(x - w / 2.0),
        top: px(y - h / 2.0),
        width: px(w),
        height: px(h),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        border: px(1.0).all(),
        border_radius: BorderRadius::all(px(round)),
        ..default()
    }
}

/// The front of a RadioMaster TX15, after the drawing in its manual, with the control `next` lit.
fn radio(commands: &mut Commands, next: Option<Control>, [sa_on, sc_on]: [bool; 2], se_in: bool) -> Entity {
    let mut parts: Vec<Entity> = vec![];
    let mut labels: Vec<Entity> = vec![];
    let edge = BorderColor::all(alpha(P.muted, 0.6));
    let mut add = |commands: &mut Commands, node: Node, bg: Color, lit: bool, tilt: f32, text: &str| {
        let mut e = commands.spawn((node, BackgroundColor(bg), edge, UiTransform::from_rotation(Rot2::degrees(tilt))));
        if !text.is_empty() {
            e.with_child((Text::new(text), font(10.0), TextColor(if lit { color(P.screen) } else { TEXT })));
        }
        if lit {
            e.insert((Lit(next.unwrap()), BorderColor::all(TEXT)));
        }
        let id = e.id();
        parts.push(id);
        id
    };
    let switch = match next {
        Some(Control::Sa(_)) => "SA",
        Some(Control::Sc(_)) => "SC",
        _ => "",
    };
    let se = matches!(next, Some(Control::Se(_)));
    // The gimbal: 0 is the left one.
    let stick = match next {
        Some(Control::Throttle(_)) => Some(0),
        Some(Control::Side) => Some(1),
        _ => None,
    };

    // Behind the body: the antenna, and the buttons SE and SF on the shoulders.
    add(commands, at(162.0, 9.0, 200.0, 14.0, 6.0), PART, false, 0.0, "");
    add(commands, at(162.0, 28.0, 26.0, 26.0, 0.0), PART, false, 0.0, "");
    let (deep, tilt) = (if se_in { 5.0 } else { 0.0 }, 42.0);
    add(commands, at(32.0 + deep, 53.0 + deep, 40.0, 20.0, 6.0), PART, se, -tilt, "SE");
    add(commands, at(293.0, 53.0, 40.0, 20.0, 6.0), PART, false, tilt, "SF");
    add(commands, at(162.5, 175.0, 295.0, 274.0, 62.0), BODY, false, 0.0, "");

    // The knobs S1 and S2, the power button, SYS and MDL, the keys, the screen and the wheel.
    for x in [120.0, 205.0] {
        add(commands, at(x, 62.0, 18.0, 18.0, 9.0), PART, false, 0.0, "");
    }
    add(commands, at(162.5, 137.0, 26.0, 26.0, 13.0), PART, false, 0.0, "");
    for x in [42.0, 283.0] {
        add(commands, at(x, 198.0, 18.0, 18.0, 9.0), PART, false, 0.0, "");
    }
    for y in [224.0, 241.0, 258.0, 275.0] {
        add(commands, at(73.0, y, 24.0, 11.0, 5.5), PART, false, 0.0, "");
    }
    add(commands, at(251.0, 250.0, 20.0, 70.0, 9.0), PART, false, 0.0, "");
    let says = match next {
        Some(Control::Throttle(Level::Down)) => "THROTTLE\nDOWN",
        Some(Control::Throttle(Level::Middle)) => "THROTTLE\nTO THE MIDDLE",
        Some(Control::Throttle(Level::Up)) => "THROTTLE\nUP",
        Some(Control::Sa(true)) => "SA\nTOWARDS YOU",
        Some(Control::Sa(false)) => "SA\nAWAY FROM YOU",
        Some(Control::Sc(true)) => "SC\nTOWARDS YOU",
        Some(Control::Sc(false)) => "SC\nAWAY FROM YOU",
        Some(Control::Side) => "RIGHT STICK\nTO ONE SIDE",
        Some(Control::Se(true)) => "SE\nPRESS IN",
        Some(Control::Se(false)) => "SE\nPRESS AGAIN: OUT",
        Some(Control::Mode(_)) => "BUTTON 1",
        _ => "",
    };
    let screen = add(commands, at(162.0, 252.0, 134.0, 80.0, 4.0), color(P.screen), false, 0.0, "");
    commands.entity(screen).with_child((
        Text::new(says),
        font(14.0),
        TextColor(LIT),
        TextLayout::justify(Justify::Center),
    ));

    // The six buttons.
    for (i, x) in [111.0, 128.0, 145.0, 179.0, 196.0, 213.0].into_iter().enumerate() {
        let lit = next == Some(Control::Mode(i as u8 + 1));
        add(commands, at(x, 198.0, 14.0, 14.0, 7.0), PART, lit, 0.0, &(i + 1).to_string());
    }

    // The gimbals.
    for (i, x) in [79.0, 247.0].into_iter().enumerate() {
        let lit = stick == Some(i);
        let well = add(commands, at(x, 138.0, WELL, WELL, WELL / 2.0), color(P.screen), false, 0.0, "");
        if lit && next == Some(Control::Throttle(Level::Middle)) {
            // Where the stick goes.
            commands.entity(well).with_child((
                at(WELL / 2.0 - 1.0, WELL / 2.0 - 1.0, KNOB + 8.0, KNOB + 8.0, KNOB),
                BorderColor::all(LIT),
            ));
        }
        let mut knob = commands.spawn((
            RadioKnob(i as u8),
            Node { border: px(1.0).all(), ..at(WELL / 2.0, WELL / 2.0, KNOB, KNOB, KNOB / 2.0) },
            BackgroundColor(MUTED),
            edge,
        ));
        if lit {
            knob.insert(Lit(next.unwrap()));
        }
        let knob = knob.id();
        commands.entity(well).add_child(knob);
    }

    // The switches SA to SD: a lever up is away from the pilot, and down is towards the pilot.
    for (name, x, y, nx, ny) in [
        ("SA", 44.0, 82.0, 28.0, 82.0),
        ("SB", 82.0, 64.0, 98.0, 78.0),
        ("SC", 243.0, 64.0, 227.0, 78.0),
        ("SD", 281.0, 82.0, 297.0, 82.0),
    ] {
        let lit = switch == name;
        let down = name == "SA" && sa_on || name == "SC" && sc_on;
        add(commands, at(x, y, 20.0, 20.0, 10.0), PART, false, 0.0, "");
        add(commands, at(x, y + if down { 9.0 } else { -9.0 }, 8.0, 22.0, 4.0), MUTED, lit, 0.0, "");
        let label = commands
            .spawn((
                Node { border: px(0.0).all(), ..at(nx, ny, 20.0, 12.0, 0.0) },
                children![(Text::new(name), font(10.0), TextColor(if lit { LIT } else { TEXT }))],
            ))
            .id();
        labels.push(label);
    }

    parts.append(&mut labels);

    // Which way it goes.
    let arrows: &[(f32, f32, bool)] = match next {
        Some(Control::Throttle(Level::Down)) => &[(112.0, 134.0, true), (112.0, 143.0, true)],
        Some(Control::Throttle(_)) => &[(112.0, 134.0, false), (112.0, 143.0, false)],
        Some(Control::Sa(true)) => &[(60.0, 82.0, true), (60.0, 91.0, true)],
        Some(Control::Sa(false)) => &[(60.0, 82.0, false), (60.0, 91.0, false)],
        Some(Control::Sc(true)) => &[(262.0, 60.0, true), (262.0, 69.0, true)],
        Some(Control::Sc(false)) => &[(262.0, 60.0, false), (262.0, 69.0, false)],
        Some(Control::Se(_)) => &[(12.0, 28.0, true), (12.0, 37.0, true)],
        Some(Control::Mode(_)) => &[(111.0, 174.0, true), (111.0, 183.0, true)],
        _ => &[],
    };
    for &(x, y, down) in arrows {
        for side in [-1.0, 1.0] {
            let tilt = if down { -side } else { side } * 40.0;
            parts.push(
                commands
                    .spawn((
                        Arrow,
                        Node { border: px(0.0).all(), ..at(x + side * 4.0, y, 12.0, 3.0, 1.5) },
                        BackgroundColor(LIT),
                        UiTransform::from_rotation(Rot2::degrees(tilt)),
                    ))
                    .id(),
            );
        }
    }
    if next == Some(Control::Side) {
        // To the left or to the right: on both sides of the right gimbal's middle.
        for (x, way) in [(220.0, -1.0), (211.0, -1.0), (274.0, 1.0), (283.0, 1.0)] {
            for half in [-1.0, 1.0] {
                parts.push(
                    commands
                        .spawn((
                            Arrow,
                            Node { border: px(0.0).all(), ..at(x, 138.0 + half * 4.0, 12.0, 3.0, 1.5) },
                            BackgroundColor(LIT),
                            UiTransform::from_rotation(Rot2::degrees(way * half * -50.0)),
                        ))
                        .id(),
                );
            }
        }
    }
    commands
        .spawn((Picture(Hands::Radio), Node { width: px(RADIO.x), height: px(RADIO.y), flex_shrink: 0.0, ..default() }))
        .add_children(&parts)
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::SimCore;
    use crate::takeoff::Watch;
    use std::sync::{Arc, Mutex};

    fn core(aircraft: &str) -> SimCore {
        SimCore::new((simulation_aircraft::find(aircraft).unwrap().params)(), vec![], false, 9002)
    }

    fn list(c: &SimCore, hands: Hands) -> List {
        List::of(c, &Watch::default(), hands, None)
    }

    /// The panel, for a pilot with this in their hands. No window.
    fn panel(app: &mut App, c: SimCore, steps: List) {
        let mut hud = HudState::default();
        (hud.steps_shown, hud.steps) = (true, steps);
        app.insert_resource(SharedSim(Arc::new(Mutex::new(c))))
            .insert_resource(hud)
            .init_resource::<PadOverlayState>()
            .init_resource::<RadioOverlayState>()
            .add_systems(Startup, |mut commands: Commands| spawn_takeoff_panel(&mut commands))
            .add_systems(Update, update_takeoff_panel);
    }

    fn shown(c: SimCore, hands: Hands) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let steps = list(&c, hands);
        panel(&mut app, c, steps);
        app.update();
        app.update();
        app
    }

    fn all<T: Component, R>(app: &mut App, f: impl Fn(&T) -> R) -> Vec<R> {
        app.world_mut().query::<&T>().iter(app.world()).map(f).collect()
    }

    /// With the keyboard, the panel has the keys of the steps and no picture of a controller.
    #[test]
    fn the_keyboard_shows_only_the_keys_to_press() {
        let mut app = shown(core("air65"), Hands::Keyboard);
        assert_eq!(all(&mut app, |k: &KeyCap| k.0), ["0", "B", "3", "Shift"]);
        assert!(all(&mut app, |p: &Picture| p.0).is_empty());
    }

    /// With a radio, the picture of the radio lights the next control, and follows the steps.
    #[test]
    fn the_radio_lights_the_next_control() {
        let mut app = shown(core("air65"), Hands::Radio);
        assert_eq!(all(&mut app, |p: &Picture| p.0), [Hands::Radio]);
        assert_eq!(all(&mut app, |l: &Lit| l.0), [Control::Sa(true)]);
        assert!(all(&mut app, |k: &KeyCap| k.0).is_empty());

        let core = app.world().resource::<SharedSim>().0.clone();
        core.lock().unwrap().set_arm_switch(true);
        let steps = list(&core.lock().unwrap(), Hands::Radio);
        app.world_mut().resource_mut::<HudState>().steps = steps;
        app.update();
        app.update();
        assert_eq!(all(&mut app, |l: &Lit| l.0), [Control::Throttle(Level::Middle)]);
        assert_eq!(all(&mut app, |p: &Picture| p.0), [Hands::Radio], "the old picture is gone");
    }

    /// On its back, the picture lights SC and then the right stick.
    #[test]
    fn the_radio_lights_turtle_mode() {
        for (turtle, lit) in [(false, Control::Sc(true)), (true, Control::Side)] {
            let mut app = shown(over(turtle), Hands::Radio);
            assert_eq!(all(&mut app, |l: &Lit| l.0), [lit]);
        }
        let mut app = shown(over(false), Hands::Keyboard);
        assert_eq!(all(&mut app, |k: &KeyCap| k.0), ["0", "F", "B", "A", "D"]);
    }

    /// The whoop on its back, and in turtle mode or not.
    fn over(turtle: bool) -> SimCore {
        let mut c = core("air65");
        (c.domain.state.phase, c.domain.state.on_ground) = (simulation_physics::Phase::Flying, true);
        c.domain.state.rot *= Quat::from_rotation_z(std::f32::consts::PI);
        c.set_turtle_switch(turtle);
        c.set_arm_switch(turtle);
        c
    }

    /// With a gamepad, its next button pulses.
    #[test]
    fn the_gamepad_lights_the_next_button() {
        let mut app = shown(core("air65"), Hands::Gamepad);
        assert_eq!(all(&mut app, |p: &Picture| p.0), [Hands::Gamepad]);
        let bright: Vec<_> = app
            .world_mut()
            .query::<(&ButtonVis, &BackgroundColor)>()
            .iter(app.world())
            .filter(|(_, bg)| bg.0 != PART)
            .map(|(b, _)| b.0)
            .collect();
        assert_eq!(bright, [GamepadButton::LeftTrigger], "L arms");
    }

    #[test]
    fn it_goes_when_the_plane_flies() {
        let mut app = shown(core("air65"), Hands::Radio);
        app.world_mut().resource_mut::<HudState>().steps_shown = false;
        app.update();
        let hidden = app.world_mut().query_filtered::<&Visibility, With<TakeoffPanel>>();
        assert_eq!(*{ hidden }.single(app.world()).unwrap(), Visibility::Hidden);
    }

    /// Draws the panel into `SIM001_PICTURES`, with no window, to look at:
    /// `SIM001_PICTURES=dir cargo test --release --bin sim001 draw_the_panel -- --ignored`
    #[test]
    #[ignore = "needs a graphics card, and writes pictures"]
    fn draw_the_panel() {
        use bevy::camera::RenderTarget;
        use bevy::render::render_resource::TextureFormat;
        use bevy::render::view::screenshot::{Screenshot, save_to_disk};
        let dir = std::env::var("SIM001_PICTURES").expect("SIM001_PICTURES");
        let vtol = |arm: bool, mode: &str| {
            let mut c = SimCore::new((simulation_aircraft::find("t1s-vtol").unwrap().params)(), vec![], true, 9002);
            (c.ap.connected, c.ap.prearm_ok, c.radio_arm, c.radio_mode) = (true, true, Some(arm), Some(1500));
            c.ap.gcs = Some((std::time::Instant::now(), arm, mode.into()));
            c
        };
        let whoop = |on: bool, throttle: f32| {
            let mut c = core("air65");
            c.domain.sticks.throttle = 0.0;
            c.set_arm_switch(on);
            c.domain.sticks.throttle = throttle;
            c
        };
        for (name, steps, c) in [
            ("radio-throttle", whoop(false, 0.6), Hands::Radio),
            ("radio-sa-on", whoop(false, 0.0), Hands::Radio),
            ("radio-lift-off", whoop(true, 0.1), Hands::Radio),
            ("radio-turtle-on", over(false), Hands::Radio),
            ("radio-turtle-stick", over(true), Hands::Radio),
            ("gamepad-turtle", over(false), Hands::Gamepad),
            ("keyboard-turtle", over(false), Hands::Keyboard),
            ("radio-vtol-mode", vtol(false, "FBWA"), Hands::Radio),
            ("radio-vtol-arm", vtol(false, "QHOVER"), Hands::Radio),
            ("radio-throw", core("t1s-ranger"), Hands::Radio),
            ("gamepad-arm", whoop(false, 0.0), Hands::Gamepad),
            ("keyboard-whoop", whoop(false, 0.0), Hands::Keyboard),
            ("keyboard-ranger", core("t1s-ranger"), Hands::Keyboard),
        ]
        // (Now: what the console says of ArduPilot goes stale in a few seconds.)
        .map(|(name, c, hands)| (name, list(&c, hands), c))
        {
            let mut app = App::new();
            app.add_plugins(
                DefaultPlugins
                    .set(WindowPlugin {
                        primary_window: None,
                        exit_condition: bevy::window::ExitCondition::DontExit,
                        ..default()
                    })
                    .disable::<bevy::winit::WinitPlugin>()
                    .disable::<bevy::log::LogPlugin>(),
            );
            let mut image = Image::new_target_texture(1280, 720, TextureFormat::Bgra8UnormSrgb, None);
            image.sampler = bevy::image::ImageSampler::linear();
            let image = app.world_mut().resource_mut::<Assets<Image>>().add(image);
            app.insert_resource(ClearColor(Color::srgb(0.45, 0.6, 0.75)));
            app.world_mut().spawn((Camera2d, bevy::ui::IsDefaultUiCamera, RenderTarget::Image(image.clone().into())));
            panel(&mut app, c, steps);
            app.finish();
            app.cleanup();
            let file = format!("{dir}/{name}.png");
            let _ = std::fs::remove_file(&file);
            // (The shaders of the UI take a second to compile.)
            for i in 0..600 {
                if i == 200 {
                    app.world_mut().spawn(Screenshot::image(image.clone())).observe(save_to_disk(file.clone()));
                }
                app.update();
                std::thread::sleep(std::time::Duration::from_millis(5));
                if std::path::Path::new(&file).exists() {
                    break;
                }
            }
            assert!(std::path::Path::new(&file).exists(), "{file}");
        }
    }
}

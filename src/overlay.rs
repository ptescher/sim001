//! What the games draw over the view, as part of the HUD: a ring round each place that starts a
//! game, the line of the trick to fly, and what to do next. It is drawn on the screen, not in the
//! world, so the world, its light and the other cameras (the ground station's) know nothing of it.

use crate::camera::{CamMode, CamState, MainCamera};
use crate::places::Place;
use crate::sim::{FlightMode, SimCore};
use crate::theme::{P, alpha, color};
use crate::{SharedSim, SimSet, surface};
use bevy::prelude::*;

/// The straight pieces that the rings and the line are made of.
const PIECES: usize = 720;
/// How many pieces a ring has, a circle of its globe, and the circle on the ground.
const RING: usize = 36;
const GLOBE: usize = 24;
const FOOT: usize = 16;
/// The line of the trick (px).
const WIDTH: f32 = 3.0;
/// A plane is near a place within this many of its radii.
const NEAR: f32 = 6.0;
/// A piece is this square (px), stretched and turned into its line: so it moves without a new layout.
const SQUARE: f32 = 10.0;

#[derive(Component)]
struct Overlay;
#[derive(Component)]
struct Piece(usize);
/// The name under place `.0`.
#[derive(Component)]
struct PlaceName(usize);
#[derive(Component)]
struct Prompt;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, update.after(crate::camera::update_camera).in_set(SimSet::Visual));
}

fn spawn(mut commands: Commands) {
    let font = |s: f32| TextFont { font_size: FontSize::Px(s), ..default() };
    commands
        .spawn((
            Overlay,
            // Over the scene, under the rest of the HUD.
            GlobalZIndex(-1),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100.0),
                height: percent(100.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .with_children(|root| {
            for i in 0..PIECES {
                root.spawn((
                    Piece(i),
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(0.0),
                        top: px(0.0),
                        width: px(SQUARE),
                        height: px(SQUARE),
                        ..default()
                    },
                    UiTransform::IDENTITY,
                    BackgroundColor(Color::NONE),
                    Visibility::Hidden,
                ));
            }
            for i in 0..4 {
                root.spawn((
                    PlaceName(i),
                    Text::default(),
                    font(14.0),
                    TextColor(color(P.text)),
                    BackgroundColor(alpha(P.screen, 0.55)),
                    Node {
                        position_type: PositionType::Absolute,
                        padding: UiRect::axes(px(4.0), px(1.0)),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            }
            root.spawn(Node {
                position_type: PositionType::Absolute,
                top: percent(20.0),
                width: percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            })
            .with_child((
                Prompt,
                Text::default(),
                font(24.0),
                TextColor(color(P.text)),
                TextLayout::justify(Justify::Center),
                BackgroundColor(alpha(P.screen, 0.55)),
                // (Between the readings on the left and the game panel on the right.)
                Node { padding: UiRect::axes(px(12.0), px(4.0)), max_width: px(620.0), ..default() },
                Visibility::Hidden,
            ));
        });
}

/// A mode that keeps the plane level flies no tricks: what to do about it.
fn too_level(c: &SimCore) -> Option<String> {
    if c.ap.enabled && !c.domain.direct {
        let (_, mode) = c.ap.vehicle()?;
        return (!matches!(mode, "MANUAL" | "ACRO"))
            .then(|| format!("{mode} keeps the plane level. Press J to fly it from the sticks"));
    }
    (c.domain.mode == FlightMode::Angle)
        .then(|| "ANGLE keeps you level. Change to ACRO: press M, or use the mode switch of the radio".into())
}

/// What the middle of the view says about the tricks.
pub fn prompt(c: &SimCore) -> Option<String> {
    let said = c.domain.tricks.as_ref()?.prompt()?;
    Some(match too_level(c) {
        Some(why) => format!("{said}\n{why}"),
        None => said,
    })
}

/// A straight line of the overlay, in the world (m).
#[derive(Clone, Copy, Debug)]
struct Stroke {
    a: Vec3,
    b: Vec3,
    /// How thick it would be in the world: near lines are thicker on the screen.
    width: f32,
    tint: Color,
}

/// How a place looks: the one the plane flies toward stands out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    Plain,
    Aimed,
    Dim,
}

impl Look {
    fn of(place: usize, aimed: Option<usize>) -> Look {
        match aimed {
            None => Look::Plain,
            Some(i) if i == place => Look::Aimed,
            Some(_) => Look::Dim,
        }
    }

    fn alpha(self) -> f32 {
        match self {
            Look::Plain => 0.85,
            Look::Aimed => 1.0,
            Look::Dim => 0.4,
        }
    }
}

/// A closed circle, in the plane of `u` and `v`.
fn circle(at: Vec3, u: Vec3, v: Vec3, pieces: usize) -> impl Iterator<Item = (Vec3, Vec3)> {
    let point = move |i: usize| {
        let (sin, cos) = (i as f32 / pieces as f32 * std::f32::consts::TAU).sin_cos();
        at + u * cos + v * sin
    };
    (0..pieces).map(move |i| (point(i), point(i + 1)))
}

/// The lines of a place: a ring round it, a globe in it that stands still as the eye goes round
/// (its near side is bright), and a pole to the circle on the ground under it.
fn marks(place: &Place, eye: Vec3, foot: &[Vec3], look: Look) -> Vec<Stroke> {
    let (at, r) = (place.at, place.radius);
    let width = r * if look == Look::Aimed { 0.075 } else { 0.05 };
    let blue = |a: f32| alpha(P.info, a * look.alpha());
    let mut out = vec![];
    let to = (at - eye).normalize_or(Vec3::NEG_Z);
    let (right, up) = to.any_orthonormal_pair();

    let mut pole = vec![];
    if let Some(ground) = foot.first() {
        pole.push((at - Vec3::Y * r, at.with_y(ground.y)));
    }
    let ring: Vec<_> = circle(at, right * r, up * r, RING).collect();
    // (First what is behind.)
    if look != Look::Dim {
        out.extend(ring.iter().chain(&pole).map(|&(a, b)| Stroke { a, b, width, tint: edge() }));
    }
    for (u, v) in [(Vec3::X, Vec3::Z), (Vec3::X, Vec3::Y), (Vec3::Z, Vec3::Y)] {
        out.extend(circle(at, u * r, v * r, GLOBE).map(|(a, b)| {
            let near = ((a + b) * 0.5 - at).dot(to) < 0.0;
            Stroke { a, b, width: 0.6 * width, tint: blue(if near { 0.65 } else { 0.2 }) }
        }));
    }
    let around = foot.windows(2).map(|w| (w[0], w[1]));
    out.extend(around.chain(pole).map(|(a, b)| Stroke { a, b, width: 0.8 * width, tint: blue(0.8) }));
    out.extend(ring.into_iter().map(|(a, b)| Stroke { a, b, width, tint: blue(1.0) }));
    out
}

/// What is behind the lines, so that they show on a bright sky.
fn edge() -> Color {
    alpha(P.screen, 0.45)
}

/// The closed circle on the ground under a place.
fn foot_of(place: &Place, ground: impl Fn(f32, f32) -> f32) -> Vec<Vec3> {
    let r = 0.5 * place.radius;
    let height = ground(place.at.x, place.at.z);
    circle(place.at.with_y(height), Vec3::X * r, Vec3::Z * r, FOOT)
        .map(|(a, _)| a)
        .chain([place.at.with_y(height) + Vec3::X * r])
        .collect()
}

/// How thick a line of `width` (m) is on the screen (px), where a metre is `px_per_m`.
fn thickness(width: f32, px_per_m: f32) -> f32 {
    (width * px_per_m).clamp(1.5, 9.0)
}

/// Near a place, a line from the plane to the ground, to compare with the pole of the place.
/// Not from the cockpit, where it would go through the eye.
fn plumb(plane: Vec3, eye: Vec3, places: &[Place], ground: f32) -> Vec<Stroke> {
    let Some(place) = places.iter().find(|p| p.at.distance(plane) < NEAR * p.radius) else { return vec![] };
    let r = place.radius;
    if eye.distance(plane) < 0.15 * r {
        return vec![];
    }
    let foot = plane.with_y(ground);
    let width = 0.04 * r;
    let mut out = vec![
        Stroke { a: plane, b: foot, width, tint: edge() },
        Stroke { a: plane, b: foot, width, tint: alpha(P.text, 0.8) },
    ];
    let around = circle(foot, Vec3::X * 0.2 * r, Vec3::Z * 0.2 * r, FOOT);
    out.extend(around.map(|(a, b)| Stroke { a, b, width, tint: alpha(P.text, 0.8) }));
    out
}

/// The name of a place, and how far the plane is from getting in.
fn label(place: &Place, plane: Vec3) -> String {
    let far = (place.at.distance(plane) - place.radius).max(0.0);
    let digits = if far < 9.95 { 1 } else { 0 };
    format!("{}  {far:.digits$} m", place.start.name())
}

/// Near a place, which way it is in depth, for a pilot who stands at `eye`: from the ground, a plane
/// in front of a place looks the same as one behind it.
fn depth(place: &Place, plane: Vec3, eye: Vec3) -> Option<&'static str> {
    if place.at.distance(plane) > NEAR * place.radius {
        return None;
    }
    let behind = (plane - place.at).dot((place.at - eye).normalize_or(Vec3::NEG_Z));
    (behind.abs() > place.radius).then_some(if behind > 0.0 { "COME BACK" } else { "FLY OUT" })
}

/// The square stretched and turned to the line from `a` to `b` on the screen, `width` thick (px).
fn piece(a: Vec2, b: Vec2, width: f32) -> UiTransform {
    let d = b - a;
    let corner = (a + b) * 0.5 - Vec2::splat(0.5 * SQUARE);
    UiTransform {
        translation: Val2::px(corner.x, corner.y),
        // (A little longer than it is, to close the corners.)
        scale: Vec2::new(d.length() + 0.35 * width, width) / SQUARE,
        rotation: Rot2::radians(d.y.atan2(d.x)),
    }
}

#[allow(clippy::type_complexity)]
fn update(
    sim: Res<SharedSim>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    root: Single<&ComputedNode, With<Overlay>>,
    mut pieces: Query<
        (&Piece, &mut UiTransform, &mut BackgroundColor, &mut Visibility),
        (Without<PlaceName>, Without<Prompt>),
    >,
    mut names: Query<(&PlaceName, &mut Text, &mut TextColor, &mut Node, &mut Visibility), Without<Prompt>>,
    mut said: Single<(&mut Text, &mut Visibility), With<Prompt>>,
    pilot_view: Option<Res<CamState>>,
    // The circles on the ground: the ground is asked once, not at every frame.
    mut feet: Local<(Vec<Place>, Vec<Vec<Vec3>>)>,
) {
    let c = sim.0.lock().unwrap();
    let size = root.size() * root.inverse_scale_factor();
    let view = camera.single().ok();
    let on_screen = |p: Vec3| {
        let (cam, at) = view?;
        let ndc = cam.world_to_ndc(at, p)?;
        (ndc.z > 0.0 && ndc.z < 1.0 && ndc.x.abs() < 3.0 && ndc.y.abs() < 3.0)
            .then(|| Vec2::new(ndc.x + 1.0, 1.0 - ndc.y) * 0.5 * size)
    };

    // How many pixels a metre is, at a point.
    let scale = |p: Vec3| {
        view.map_or(0.0, |(cam, at)| {
            let depth = (p - at.translation()).dot(*at.forward()).max(0.1);
            cam.clip_from_view().y_axis.y * 0.5 * size.y / depth
        })
    };

    let mut lines: Vec<(Vec2, Vec2, f32, Color)> = vec![];
    let plane = c.domain.state.pos;
    let places = if c.places_open() { c.places.as_slice() } else { &[] };
    let aimed = crate::places::aimed(places, plane, c.domain.state.vel);
    if feet.0 != places {
        *feet = (places.to_vec(), places.iter().map(|p| foot_of(p, surface::height)).collect());
    }
    if let Some((_, eye)) = view {
        let eye = eye.translation();
        let mut strokes = vec![];
        // The one the plane flies toward goes over the others.
        let mut order: Vec<usize> = (0..places.len()).collect();
        order.sort_by_key(|&i| Some(i) == aimed);
        for i in order {
            strokes.extend(marks(&places[i], eye, &feet.1[i], Look::of(i, aimed)));
        }
        if !places.is_empty() {
            strokes.extend(plumb(plane, eye, places, surface::height(plane.x, plane.z)));
        }
        for s in strokes {
            if let (Some(a), Some(b)) = (on_screen(s.a), on_screen(s.b)) {
                // (What is behind a line shows on both sides of it, however thick the line is.)
                let rim = if s.tint == edge() { 4.0 } else { 0.0 };
                lines.push((a, b, thickness(s.width, scale((s.a + s.b) * 0.5)) + rim, s.tint));
            }
        }
    }
    if let Some(line) = c.domain.tricks.as_ref().and_then(|t| t.line()) {
        for w in line.windows(2) {
            if let (Some(a), Some(b)) = (on_screen(w[0]), on_screen(w[1])) {
                lines.push((a, b, WIDTH, alpha(P.caution, 0.85)));
            }
        }
    }

    for (piece_of, mut at, mut tint, mut vis) in &mut pieces {
        let Some(&(a, b, width, colour)) = lines.get(piece_of.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        at.set_if_neq(piece(a, b, width));
        tint.set_if_neq(BackgroundColor(colour));
        vis.set_if_neq(Visibility::Inherited);
    }
    for (name, mut text, mut tint, mut node, mut vis) in &mut names {
        let at = places.get(name.0).and_then(|p| Some((p, on_screen(p.at - Vec3::Y * 1.2 * p.radius)?)));
        let Some((p, at)) = at else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let look = Look::of(name.0, aimed);
        let mut said = label(p, plane);
        let from_the_ground = pilot_view.as_ref().is_none_or(|v| v.mode == CamMode::LineOfSight);
        if let Some((_, eye)) = view.filter(|_| from_the_ground && look != Look::Dim)
            && let Some(way) = depth(p, plane, eye.translation())
        {
            said = format!("{said}  {way}");
        }
        (node.left, node.top) = (px(at.x - 4.0 * said.len() as f32), px(at.y));
        text.set_if_neq(Text::new(said));
        tint.set_if_neq(TextColor(match look {
            Look::Plain => color(P.text),
            Look::Aimed => color(P.info),
            Look::Dim => alpha(P.text, 0.6),
        }));
        vis.set_if_neq(Visibility::Inherited);
    }
    let (text, vis) = &mut *said;
    match prompt(&c) {
        Some(p) => {
            text.set_if_neq(Text::new(p));
            vis.set_if_neq(Visibility::Inherited);
        }
        None => {
            vis.set_if_neq(Visibility::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_lies_between_its_ends() {
        let t = piece(Vec2::new(10.0, 10.0), Vec2::new(10.0, 50.0), 4.0);
        assert_eq!(t.translation, Val2::px(10.0 - 0.5 * SQUARE, 30.0 - 0.5 * SQUARE), "about its middle");
        assert!((t.scale * SQUARE).distance(Vec2::new(41.4, 4.0)) < 1e-3, "{:?}", t.scale);
        assert!((t.rotation.as_degrees() - 90.0).abs() < 1e-3);
    }

    fn tag() -> Place {
        Place { start: crate::places::Start::Tag, at: Vec3::new(0.0, 25.0, -100.0), radius: 7.0 }
    }

    /// The side of a place that is near the eye is brighter than its far side.
    #[test]
    fn the_near_side_of_a_place_is_the_bright_one() {
        let (place, eye) = (tag(), Vec3::new(0.0, 1.7, 0.0));
        let strokes = marks(&place, eye, &[], Look::Plain);
        let to_eye = (eye - place.at).normalize();
        let brightest = |near: bool| {
            strokes
                .iter()
                .filter(|s| {
                    let out = ((s.a + s.b) * 0.5 - place.at).dot(to_eye);
                    s.tint != edge() && if near { out > 1.0 } else { out < -1.0 }
                })
                .map(|s| s.tint.alpha())
                .reduce(f32::max)
                .expect("lines on both sides")
        };
        assert!(brightest(true) > 2.0 * brightest(false));
    }

    /// The lines of a near place are thicker than those of a far one, within what looks right.
    #[test]
    fn near_lines_are_thicker() {
        assert!(thickness(0.4, 20.0) > 1.5 * thickness(0.4, 8.0));
        assert!(thickness(0.4, 0.1) >= 1.5, "far away it can still be seen");
        assert!(thickness(0.4, 1000.0) <= 10.0, "and near by it does not fill the view");
    }

    /// A pole stands from the ground to the bottom of the place, so that the eye finds where it is.
    #[test]
    fn a_pole_joins_a_place_to_the_ground() {
        let place = tag();
        let foot = foot_of(&place, |_, _| 3.0);
        let strokes = marks(&place, Vec3::ZERO, &foot, Look::Plain);
        let (top, ground) = (place.at - Vec3::Y * place.radius, place.at.with_y(3.0));
        assert!(strokes.iter().any(|s| s.a.distance(top) < 0.01 && s.b.distance(ground) < 0.01));
        assert!(strokes.iter().filter(|s| s.a.y == 3.0 && s.b.y == 3.0).count() >= 12, "a circle on the ground");
    }

    /// The place that the plane flies toward stands out, and every line has a piece to be drawn with.
    #[test]
    fn the_place_ahead_stands_out() {
        let foot = foot_of(&tag(), |_, _| 0.0);
        let ring = |look| *marks(&tag(), Vec3::ZERO, &foot, look).last().unwrap();
        let (aimed, plain, dim) = (ring(Look::Aimed), ring(Look::Plain), ring(Look::Dim));
        assert!(aimed.width > plain.width && aimed.tint.alpha() > 2.0 * dim.tint.alpha());
        let most =
            4 * marks(&tag(), Vec3::ZERO, &foot, Look::Plain).len() + plumb(tag().at, Vec3::ZERO, &[tag()], 0.0).len();
        assert!(most <= PIECES, "{most}");
    }

    /// Near a place the plane has a line to the ground too: the two feet say which is farther away.
    #[test]
    fn the_plane_has_a_plumb_line_near_a_place() {
        let (place, pilot) = (tag(), Vec3::new(0.0, 1.7, 0.0));
        let near = place.at + Vec3::new(5.0, 2.0, 20.0);
        let strokes = plumb(near, pilot, &[place], 0.0);
        assert!(strokes.iter().any(|s| s.a == near && s.b == near.with_y(0.0)));
        assert!(plumb(place.at + Vec3::Z * 80.0, pilot, &[place], 0.0).is_empty(), "far from it");
        assert!(plumb(near, near + Vec3::Z * 0.2, &[place], 0.0).is_empty(), "seen from the cockpit");
        assert!(plumb(near, pilot, &[], 0.0).is_empty(), "no places are shown");
    }

    /// The name says how far the plane has to fly to get in.
    #[test]
    fn the_name_has_the_distance_from_the_plane() {
        let place = tag();
        assert_eq!(label(&place, place.at + Vec3::Z * 69.0), "TAG  62 m");
        assert_eq!(label(&place, place.at + Vec3::X * 10.5), "TAG  3.5 m");
        assert_eq!(label(&place, place.at), "TAG  0.0 m");
    }

    /// From the ground the eye cannot tell if the plane is in front of a place or behind it: the name says it.
    #[test]
    fn the_name_says_when_the_plane_is_behind_the_place() {
        let (place, pilot) = (tag(), Vec3::new(0.0, 1.7, 0.0));
        let out = (place.at - pilot).normalize();
        assert_eq!(depth(&place, place.at + out * 20.0, pilot), Some("COME BACK"));
        assert_eq!(depth(&place, place.at - out * 20.0, pilot), Some("FLY OUT"));
        assert_eq!(depth(&place, place.at + Vec3::X * 20.0, pilot), None, "beside it, as far away");
        assert_eq!(depth(&place, place.at - out * 60.0, pilot), None, "still on its way");
    }

    /// In ANGLE the whoop's lessons say that it has to be another mode.
    #[test]
    fn the_prompt_says_when_the_mode_flies_no_tricks() {
        let mut c = SimCore::new((simulation_aircraft::find("air65").unwrap().params)(), vec![], false, 9002);
        assert_eq!(prompt(&c), None);
        c.next_tricks();
        assert_eq!(prompt(&c), None, "not on the ground: there the HUD has the steps to take off");
        c.set_arm_switch(true);
        c.domain.sticks.throttle = 0.6;
        for _ in 0..600 {
            c.step_standalone(1.0 / 600.0);
        }
        assert!(prompt(&c).unwrap().contains("ANGLE keeps you level"), "{:?}", prompt(&c));
        c.domain.mode = FlightMode::Acro;
        assert_eq!(prompt(&c).unwrap(), "Fly level at 4 m or higher");
    }

    /// Draws the overlay into `SIM001_PICTURES`, with no window and an empty sky, to look at:
    /// `SIM001_PICTURES=dir cargo test --release --bin sim001 draw_the_overlay -- --ignored`
    #[test]
    #[ignore = "needs a graphics card, and writes pictures"]
    fn draw_the_overlay() {
        use crate::stunts::Stunt;
        use bevy::camera::RenderTarget;
        use bevy::render::render_resource::TextureFormat;
        use bevy::render::view::screenshot::{Screenshot, save_to_disk};
        use recreation_tricks::Trick;
        let dir = std::env::var("SIM001_PICTURES").expect("SIM001_PICTURES");
        let flying = || {
            let mut c = SimCore::new((simulation_aircraft::find("t1s-ranger").unwrap().params)(), vec![], false, 9002);
            c.domain.places_on = true;
            c.domain.state.phase = simulation_physics::Phase::Flying;
            (c.domain.state.pos, c.domain.state.rot) =
                (SimCore::field().pilot + Vec3::new(0.0, 40.0, -70.0), Quat::IDENTITY);
            c.domain.state.vel = Vec3::NEG_Z * 19.0;
            c
        };
        let fly = |c: &mut SimCore, stunt: &mut Stunt, secs: f32| {
            for _ in 0..(secs * 600.0) as usize {
                c.domain.sticks = stunt.fly(c, 1.0 / 600.0);
                c.step_standalone(1.0 / 600.0);
            }
        };
        // Behind the place for tag as the pilot sees it, and on the way to it.
        let near_tag = || {
            let mut c = flying();
            let place = c.places[0];
            c.domain.state.pos = place.at + Vec3::new(14.0, 3.0, -22.0);
            c.domain.state.vel = (place.at - c.domain.state.pos).normalize() * 18.0;
            c
        };
        let lesson = |secs: f32| {
            let mut c = flying();
            c.next_tricks();
            fly(&mut c, &mut Stunt::new(Trick::Roll), 6.0);
            fly(&mut c, &mut Stunt::new(Trick::Loop), secs);
            c
        };
        let mut calls = flying();
        calls.next_tricks();
        calls.next_tricks();
        fly(&mut calls, &mut Stunt::new(Trick::Loop), 1.5);
        let pilot = SimCore::field().pilot + Vec3::Y * 1.7;
        for (name, c, side) in [
            ("places", flying(), false),
            ("places-near", near_tag(), false),
            ("lesson-start", lesson(1.0), false),
            ("lesson-loop", lesson(3.4), true),
            (
                "lesson-in-hand",
                {
                    let mut c =
                        SimCore::new((simulation_aircraft::find("t1s-ranger").unwrap().params)(), vec![], false, 9002);
                    c.next_tricks();
                    c.step_standalone(1.0 / 600.0);
                    c
                },
                false,
            ),
            ("calls", calls, false),
        ] {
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
            let mut target = || {
                let image = Image::new_target_texture(1600, 900, TextureFormat::Bgra8UnormSrgb, None);
                app.world_mut().resource_mut::<Assets<Image>>().add(image)
            };
            let (scene, image) = (target(), target());
            app.insert_resource(ClearColor(Color::srgb(0.45, 0.6, 0.75)));
            // The pilot looks down the field; the lessons are seen from behind or beside the plane.
            let at = if name.starts_with("places") {
                Transform::from_translation(pilot).looking_at(pilot + Vec3::new(0.0, 14.0, -60.0), Vec3::Y)
            } else {
                let off = if side { Vec3::new(45.0, 5.0, 12.0) } else { Vec3::new(4.0, 7.0, 22.0) };
                Transform::from_translation(c.domain.state.pos + off)
                    .looking_at(c.domain.state.pos + Vec3::NEG_Z * 8.0, Vec3::Y)
            };
            app.world_mut().spawn((
                MainCamera,
                Camera3d::default(),
                Projection::Perspective(PerspectiveProjection { fov: 55f32.to_radians(), ..default() }),
                RenderTarget::Image(scene.into()),
                at,
            ));
            app.world_mut().spawn((
                Camera2d,
                Camera { order: 1, ..default() },
                bevy::ui::IsDefaultUiCamera,
                RenderTarget::Image(image.clone().into()),
            ));
            app.insert_resource(SharedSim(std::sync::Arc::new(std::sync::Mutex::new(c))));
            crate::games::plugin(&mut app);
            app.add_plugins(plugin);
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

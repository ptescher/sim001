//! What the games draw over the view, as part of the HUD: a balloon at each place that starts a
//! game, the line of the trick to fly, and what to do next. It is drawn on the screen, not in the
//! world, so the world, its light and the other cameras (the ground station's) know nothing of it.

use crate::camera::{CamMode, CamState, MainCamera};
use crate::places::{Place, Start};
use crate::sim::{FlightMode, SimCore};
use crate::theme::{P, alpha, color};
use crate::{SharedSim, SimSet, surface};
use bevy::prelude::*;
use recreation_tricks::Mode;

/// The straight pieces that the strings, the confetti and the line are made of.
const PIECES: usize = 280;
/// How many pieces a string has, the circle under the plane, its dashed line, and a popped balloon.
const STRING: usize = 28;
const FOOT: usize = 16;
const DASHES: usize = 10;
const CONFETTI: usize = 60;
/// How long the confetti lasts (s).
const POP: f32 = 1.4;
/// A balloon is this wide (px), and stretched to its size.
const BALLOON: f32 = 200.0;
/// The line of the trick (px).
const WIDTH: f32 = 3.0;
/// A plane is near a place within this many of its radii.
const NEAR: f32 = 6.0;
/// A piece is this square (px), stretched and turned into its line: so it moves without a new layout.
pub const SQUARE: f32 = 10.0;

#[derive(Component)]
struct Overlay;
#[derive(Component)]
struct Piece(usize);
/// The balloon of place `.0`.
#[derive(Component)]
struct Balloon(usize);
/// Its knot, in its colour.
#[derive(Component)]
struct Knot(usize);
/// Its shadow on the ground.
#[derive(Component)]
struct Shadow(usize);
/// The name under place `.0`.
#[derive(Component)]
struct PlaceName(usize);
#[derive(Component)]
struct Prompt;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, (update, crate::coach::update).after(crate::camera::update_camera).in_set(SimSet::Visual));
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
            let round = |size: f32| Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                top: px(0.0),
                width: px(size),
                height: px(size),
                border_radius: BorderRadius::all(percent(50.0)),
                ..default()
            };
            for i in 0..4 {
                let black = |a: f32| Color::srgba(0.0, 0.0, 0.0, a);
                root.spawn((
                    Shadow(i),
                    round(BALLOON),
                    UiTransform::IDENTITY,
                    BackgroundGradient::from(RadialGradient::new(
                        UiPosition::CENTER,
                        RadialGradientShape::ClosestSide,
                        vec![ColorStop::percent(black(0.45), 20.0), ColorStop::percent(black(0.0), 100.0)],
                    )),
                    Visibility::Hidden,
                ));
            }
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
                    Balloon(i),
                    round(BALLOON),
                    UiTransform::IDENTITY,
                    BackgroundGradient::default(),
                    Visibility::Hidden,
                ))
                .with_children(|balloon| {
                    balloon.spawn((
                        Knot(i),
                        Node {
                            left: px(0.5 * BALLOON - 10.0),
                            top: px(BALLOON - 9.0),
                            border_radius: BorderRadius::all(px(4.0)),
                            ..round(20.0)
                        },
                        UiTransform::from_rotation(Rot2::degrees(45.0)),
                        BackgroundColor(Color::NONE),
                    ));
                    // The shine.
                    balloon.spawn((
                        Node { left: px(0.2 * BALLOON), top: px(0.16 * BALLOON), height: px(26.0), ..round(50.0) },
                        UiTransform::from_rotation(Rot2::degrees(-38.0)),
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.6)),
                    ));
                });
            }
            for i in 0..4 {
                root.spawn((
                    PlaceName(i),
                    Text::default(),
                    font(16.0),
                    TextColor(INK),
                    BackgroundColor(Color::NONE),
                    Node {
                        position_type: PositionType::Absolute,
                        padding: UiRect::axes(px(10.0), px(3.0)),
                        border_radius: BorderRadius::all(px(12.0)),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            }
            root.spawn(Node {
                position_type: PositionType::Absolute,
                top: percent(20.0),
                width: percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(8.0),
                ..default()
            })
            .with_children(|column| {
                column.spawn((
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
                crate::coach::spawn(column);
            });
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

/// The letters on a name.
const INK: Color = Color::srgb(0.08, 0.07, 0.12);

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
}

/// A closed circle, in the plane of `u` and `v`.
fn circle(at: Vec3, u: Vec3, v: Vec3, pieces: usize) -> impl Iterator<Item = (Vec3, Vec3)> {
    let point = move |i: usize| {
        let (sin, cos) = (i as f32 / pieces as f32 * std::f32::consts::TAU).sin_cos();
        at + u * cos + v * sin
    };
    (0..pieces).map(move |i| (point(i), point(i + 1)))
}

/// How thick a line of `width` (m) is on the screen (px), where a metre is `px_per_m`.
fn thickness(width: f32, px_per_m: f32) -> f32 {
    (width * px_per_m).clamp(1.5, 9.0)
}

/// Near a place, a dashed line from the plane to the ground, to compare with the string of the balloon.
/// Not from the cockpit, where it would go through the eye.
fn plumb(plane: Vec3, eye: Vec3, places: &[Place], ground: f32) -> Vec<Stroke> {
    let Some(place) = places.iter().find(|p| p.at.distance(plane) < NEAR * p.radius) else { return vec![] };
    let r = place.radius;
    if eye.distance(plane) < 0.15 * r {
        return vec![];
    }
    let foot = plane.with_y(ground);
    let width = 0.04 * r;
    let white = Color::srgba(1.0, 1.0, 1.0, 0.85);
    let at = |dash: usize, end: f32| plane.lerp(foot, (dash as f32 + end) / (DASHES as f32 - 0.5));
    let mut out: Vec<_> = (0..DASHES).map(|i| Stroke { a: at(i, 0.0), b: at(i, 0.5), width, tint: white }).collect();
    let around = circle(foot, Vec3::X * 0.2 * r, Vec3::Z * 0.2 * r, FOOT);
    out.extend(around.map(|(a, b)| Stroke { a, b, width, tint: white }));
    out
}

/// The colour of a place's balloon.
fn paint(start: Start) -> Color {
    match start {
        Start::Tag => Color::srgb(1.0, 0.36, 0.38),
        Start::Tricks(Mode::Lessons) => Color::srgb(1.0, 0.8, 0.2),
        Start::Tricks(Mode::Calls) => Color::srgb(0.3, 0.88, 0.5),
        Start::Tricks(Mode::Freestyle) => Color::srgb(0.8, 0.52, 1.0),
    }
}

/// How solid a balloon is. The plane shows through one that is behind it on the view.
fn opacity(look: Look, covers_the_plane: bool) -> f32 {
    let solid = match look {
        Look::Plain => 0.9,
        Look::Aimed => 1.0,
        Look::Dim => 0.55,
    };
    if covers_the_plane { 0.45 * solid } else { solid }
}

/// The rubber of a balloon: light from the upper left, and dark at the far edge.
fn rubber(paint: Color, opacity: f32) -> BackgroundGradient {
    let shade = |to: Color, by: f32| paint.mix(&to, by).with_alpha(opacity);
    RadialGradient::new(
        UiPosition::TOP_LEFT.at(percent(33.0), percent(28.0)),
        RadialGradientShape::FarthestSide,
        vec![
            ColorStop::percent(shade(Color::WHITE, 0.45), 0.0),
            ColorStop::percent(paint.with_alpha(opacity), 45.0),
            ColorStop::percent(shade(Color::BLACK, 0.4), 105.0),
        ],
    )
    .into()
}

/// Where a balloon has bobbed to, from its place.
fn bob(place: usize, r: f32, time: f32) -> Vec3 {
    let t = time + 1.7 * place as f32;
    Vec3::new(0.07 * (0.8 * t).sin(), 0.06 * (1.3 * t).sin(), 0.0) * r
}

/// The string of a balloon: it wiggles from `top` to the ground, and both its ends stay where they are.
fn string(top: Vec3, foot: Vec3, r: f32, time: f32) -> Vec<(Vec3, Vec3)> {
    let point = |i: usize| {
        let along = i as f32 / STRING as f32;
        let loose = (along * std::f32::consts::PI).sin();
        let turn = 14.0 * along - 1.5 * time;
        top.lerp(foot, along) + Vec3::new(turn.sin(), 0.0, turn.cos()) * 0.13 * r * loose
    };
    (0..STRING).map(|i| (point(i), point(i + 1))).collect()
}

/// What is left of a popped balloon, `age` seconds later: it flies out, slows down, and flutters down.
fn confetti(at: Vec3, r: f32, age: f32) -> Vec<Stroke> {
    if age >= POP {
        return vec![];
    }
    (0..CONFETTI)
        .map(|i| {
            let n = i as f32;
            // (Evenly over a ball: the golden angle.)
            let y = 1.0 - 2.0 * (n + 0.5) / CONFETTI as f32;
            let (sin, cos) = (n * 2.399_963).sin_cos();
            let out = Vec3::new(cos, 0.0, sin) * (1.0 - y * y).sqrt() + Vec3::Y * y;
            let far = 0.6 + (1.4 + 0.25 * (i % 5) as f32) * (1.0 - (-4.0 * age).exp());
            let a = at + (out * far - Vec3::Y * 0.8 * age * age) * r;
            let (s, c) = (n + 9.0 * age).sin_cos();
            Stroke {
                a,
                b: a + Vec3::new(c, s, 0.0) * 0.16 * r,
                width: 0.08 * r,
                tint: paint(STARTS[i % 4]).with_alpha((2.0 * (1.0 - age / POP)).min(1.0)),
            }
        })
        .collect()
}

const STARTS: [Start; 4] =
    [Start::Tag, Start::Tricks(Mode::Lessons), Start::Tricks(Mode::Calls), Start::Tricks(Mode::Freestyle)];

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

/// A round node of `BALLOON` px, moved to `at` on the screen and stretched to `size` (px).
fn ball(at: Vec2, size: Vec2) -> UiTransform {
    let corner = at - Vec2::splat(0.5 * BALLOON);
    UiTransform { translation: Val2::px(corner.x, corner.y), scale: size / BALLOON, ..UiTransform::IDENTITY }
}

/// The square stretched and turned to the line from `a` to `b` on the screen, `width` thick (px).
pub fn piece(a: Vec2, b: Vec2, width: f32) -> UiTransform {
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
    time: Res<Time>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    root: Single<&ComputedNode, With<Overlay>>,
    mut pieces: Query<
        (&Piece, &mut UiTransform, &mut BackgroundColor, &mut Visibility),
        (Without<PlaceName>, Without<Prompt>, Without<Balloon>, Without<Shadow>, Without<Knot>),
    >,
    mut balloons: Query<
        (&Balloon, &mut UiTransform, &mut BackgroundGradient, &mut Visibility),
        (Without<PlaceName>, Without<Prompt>, Without<Shadow>),
    >,
    mut knots: Query<(&Knot, &mut BackgroundColor), Without<PlaceName>>,
    mut shadows: Query<(&Shadow, &mut UiTransform, &mut Visibility), (Without<PlaceName>, Without<Prompt>)>,
    mut names: Query<(&PlaceName, &mut Text, &mut BackgroundColor, &mut Node, &mut Visibility), Without<Prompt>>,
    mut said: Single<(&mut Text, &mut Visibility), With<Prompt>>,
    pilot_view: Option<Res<CamState>>,
    // The ground under the places is asked once, not at every frame.
    mut grounds: Local<(Vec<Place>, Vec<f32>)>,
    // The balloon that popped: where, how big, and how long ago (s).
    mut popped: Local<Option<(Vec3, f32, f32)>>,
    mut were_open: Local<bool>,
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
    if !places.is_empty() && grounds.0 != places {
        *grounds = (places.to_vec(), places.iter().map(|p| surface::height(p.at.x, p.at.z)).collect());
    }
    // A game that starts as the plane flies into its balloon pops it.
    if let Some((_, _, age)) = popped.as_mut() {
        *age += time.delta_secs();
    }
    popped.take_if(|(_, _, age)| *age >= POP);
    if *were_open && places.is_empty() && c.domain.places_on {
        *popped = c.places.iter().find(|p| p.holds(plane)).map(|p| (p.at, p.radius, 0.0));
    }
    *were_open = !places.is_empty();

    let now = time.elapsed_secs();
    // Each balloon on the view: its middle and size (px), and how solid it is.
    let mut seen: [Option<(Vec2, Vec2, f32)>; 4] = [None; 4];
    let mut shade: [Option<(Vec2, Vec2)>; 4] = [None; 4];
    if let Some((_, eye)) = view {
        let (right, up, eye) = (*eye.right(), *eye.up(), eye.translation());
        let mut strokes = vec![];
        for (i, p) in places.iter().enumerate().take(4) {
            let (at, r, look) = (p.at + bob(i, p.radius, now), p.radius, Look::of(i, aimed));
            // The one ahead breathes.
            let big = if look == Look::Aimed { 1.05 + 0.05 * (6.0 * now).sin() } else { 1.0 };
            let foot = p.at.with_y(grounds.1[i]);
            let tint = Color::WHITE.with_alpha(if look == Look::Dim { 0.4 } else { 0.9 });
            let line = string(at - Vec3::Y * 1.08 * r, foot, r, now);
            strokes.extend(line.into_iter().map(|(a, b)| Stroke { a, b, width: 0.03 * r, tint }));
            if let (Some(on), Some(a), Some(b)) =
                (on_screen(foot), on_screen(foot - right * r), on_screen(foot + right * r))
            {
                // (Flat on the ground: as thin as the eye is low.)
                let low = ((eye.y - foot.y) / eye.distance(foot).max(0.1)).clamp(0.05, 1.0);
                shade[i] = Some((on, Vec2::new(1.0, low) * a.distance(b)));
            }
            if eye.distance(at) < 1.1 * r {
                continue; // The cockpit is in it.
            }
            let span = |d: Vec3| Some(on_screen(at - d * r)?.distance(on_screen(at + d * r)?));
            if let (Some(on), Some(wide), Some(tall)) = (on_screen(at), span(right), span(up)) {
                let covers = eye.distance(plane) < eye.distance(at)
                    && on_screen(plane).is_some_and(|p| p.distance(on) < 0.65 * wide.max(tall));
                seen[i] = Some((on, Vec2::new(wide, 1.08 * tall) * big, opacity(look, covers)));
            }
        }
        if !places.is_empty() {
            strokes.extend(plumb(plane, eye, places, surface::height(plane.x, plane.z)));
        }
        if let Some((at, r, age)) = *popped {
            strokes.extend(confetti(at, r, age));
        }
        for s in strokes {
            if let (Some(a), Some(b)) = (on_screen(s.a), on_screen(s.b)) {
                lines.push((a, b, thickness(s.width, scale((s.a + s.b) * 0.5)), s.tint));
            }
        }
    }
    // The line of the trick, from the ground only: from the plane, or right behind it, you see it from its end.
    let from_the_ground = pilot_view.as_ref().is_none_or(|v| v.mode == CamMode::LineOfSight);
    if let Some(line) = c.domain.tricks.as_ref().and_then(|t| t.line()).filter(|_| from_the_ground) {
        for w in line.windows(2) {
            if let (Some(a), Some(b)) = (on_screen(w[0]), on_screen(w[1])) {
                lines.push((a, b, WIDTH, alpha(P.caution, 0.85)));
            }
        }
    }

    for (balloon, mut at, mut skin, mut vis) in &mut balloons {
        let Some((on, size, solid)) = seen[balloon.0] else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        at.set_if_neq(ball(on, size));
        skin.set_if_neq(rubber(paint(places[balloon.0].start), solid));
        vis.set_if_neq(Visibility::Inherited);
    }
    for (knot, mut tint) in &mut knots {
        if let Some((_, _, solid)) = seen[knot.0] {
            let dark = paint(places[knot.0].start).mix(&Color::BLACK, 0.3);
            tint.set_if_neq(BackgroundColor(dark.with_alpha(solid)));
        }
    }
    for (shadow, mut at, mut vis) in &mut shadows {
        match shade[shadow.0] {
            Some((on, size)) => {
                at.set_if_neq(ball(on, size));
                vis.set_if_neq(Visibility::Inherited);
            }
            None => {
                vis.set_if_neq(Visibility::Hidden);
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
        let at = places.get(name.0).and_then(|p| Some((p, on_screen(p.at - Vec3::Y * 1.35 * p.radius)?)));
        let Some((p, at)) = at else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let look = Look::of(name.0, aimed);
        let mut said = label(p, plane);
        if let Some((_, eye)) = view.filter(|_| from_the_ground && look != Look::Dim)
            && let Some(way) = depth(p, plane, eye.translation())
        {
            said = format!("{said}  {way}");
        }
        (node.left, node.top) = (px(at.x - 4.8 * said.len() as f32 - 10.0), px(at.y));
        text.set_if_neq(Text::new(said));
        tint.set_if_neq(BackgroundColor(paint(p.start).with_alpha(if look == Look::Dim { 0.55 } else { 0.95 })));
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

    /// Each game has a balloon of its own colour.
    #[test]
    fn every_balloon_has_its_own_colour() {
        for (i, a) in STARTS.iter().enumerate() {
            assert!(STARTS[i + 1..].iter().all(|b| paint(*a) != paint(*b)), "{a:?}");
        }
    }

    /// The balloon ahead is the solid one. One that has the plane in front of it lets the plane show.
    #[test]
    fn the_balloon_ahead_stands_out_and_never_hides_the_plane() {
        assert!(opacity(Look::Aimed, false) > opacity(Look::Plain, false));
        assert!(opacity(Look::Plain, false) > 1.3 * opacity(Look::Dim, false));
        for look in [Look::Aimed, Look::Plain, Look::Dim] {
            assert!(opacity(look, true) <= 0.5, "{look:?}");
        }
    }

    /// The string wiggles from the balloon to the ground, so that the eye finds where the balloon is.
    #[test]
    fn a_string_joins_a_balloon_to_the_ground() {
        let top = tag().at - Vec3::Y * 7.0;
        let line = string(top, top.with_y(3.0), 7.0, 1.3);
        assert!(line.first().unwrap().0.distance(top) < 0.01);
        assert!(line.last().unwrap().1.distance(top.with_y(3.0)) < 0.01);
        assert!(line.windows(2).all(|w| w[0].1 == w[1].0), "in one piece");
        assert!(line.iter().any(|(a, _)| a.with_y(0.0).distance(top.with_y(0.0)) > 0.3), "not a pole");
    }

    /// A balloon pops into confetti that flies out, and is soon gone.
    #[test]
    fn a_popped_balloon_is_confetti_for_a_moment() {
        let at = tag().at;
        let spread = |age: f32| confetti(at, 7.0, age).iter().map(|s| s.a.distance(at)).fold(0.0, f32::max);
        assert!(confetti(at, 7.0, 0.1).len() >= 30);
        assert!(spread(0.5) > spread(0.1));
        assert!(confetti(at, 7.0, 2.0).is_empty());
    }

    /// The lines of a near place are thicker than those of a far one, within what looks right.
    #[test]
    fn near_lines_are_thicker() {
        assert!(thickness(0.4, 20.0) > 1.5 * thickness(0.4, 8.0));
        assert!(thickness(0.4, 0.1) >= 1.5, "far away it can still be seen");
        assert!(thickness(0.4, 1000.0) <= 10.0, "and near by it does not fill the view");
    }

    /// Every line has a piece to be drawn with.
    #[test]
    fn there_are_pieces_for_every_line() {
        let most = 4 * STRING + plumb(tag().at, Vec3::ZERO, &[tag()], 0.0).len() + CONFETTI;
        assert!(most <= PIECES, "{most}");
    }

    /// Near a place the plane has a line to the ground too: the two feet say which is farther away.
    #[test]
    fn the_plane_has_a_plumb_line_near_a_place() {
        let (place, pilot) = (tag(), Vec3::new(0.0, 1.7, 0.0));
        let near = place.at + Vec3::new(5.0, 2.0, 20.0);
        let strokes = plumb(near, pilot, &[place], 0.0);
        assert!(strokes[0].a == near && strokes[DASHES - 1].b.distance(near.with_y(0.0)) < 0.01);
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
        // The whoop in its first lesson, level or in the roll.
        let whoop = |roll: f32| {
            let mut c = SimCore::new((simulation_aircraft::find("air65").unwrap().params)(), vec![], false, 9002);
            c.next_tricks();
            c.set_arm_switch(true);
            c.domain.sticks.throttle = 0.6;
            for _ in 0..900 {
                c.step_standalone(1.0 / 600.0);
            }
            c.domain.mode = FlightMode::Acro;
            c.domain.sticks =
                crate::sim::Sticks { roll, throttle: if roll > 0.0 { 0.2 } else { 0.45 }, ..Default::default() };
            for _ in 0..if roll > 0.0 { 60 } else { 1 } {
                c.step_standalone(1.0 / 600.0);
            }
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
            ("places-pop", near_tag(), false),
            (
                "places-front",
                {
                    let mut c = near_tag();
                    let at = c.places[0].at;
                    c.domain.state.pos = at.lerp(pilot, 0.25) + Vec3::Y;
                    c.domain.state.vel = (at - pilot).normalize() * 18.0;
                    c
                },
                false,
            ),
            ("whoop-ready", whoop(0.0), true),
            ("whoop-roll", whoop(1.0), true),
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
            if std::env::var("SIM001_PICTURE").is_ok_and(|only| !name.starts_with(&only)) {
                continue;
            }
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
            // The whoop is seen from its camera, in the goggles.
            let goggles = name.starts_with("whoop");
            let mut c = c;
            if goggles {
                let mut osd = crate::osd::Osd::new("");
                for (row, col, text) in [
                    (1u8, 12u8, b"AIR65".as_slice()),
                    (1, 24, b"AIR"),
                    (13, 1, b"\x04 45"),
                    (13, 23, b"  42\x07"),
                    (14, 1, b"\x914.11\x06"),
                    (14, 12, b"\x9c00:42"),
                    (14, 23, b" 6.70\x9a"),
                ] {
                    osd.take(&[&[3, row, col, 0], text].concat());
                }
                osd.take(&[4]);
                c.whoop_link = Some(Default::default());
                c.whoop_link.as_mut().unwrap().osd = Some(osd);
                app.init_resource::<CamState>()
                    .init_resource::<crate::hud::HudState>()
                    .insert_resource(crate::osd::Font::load(std::path::Path::new("")))
                    .add_plugins(crate::osd::plugin);
                app.world_mut().resource_mut::<CamState>().mode = CamMode::Fpv;
            }
            app.insert_resource(SharedSim(std::sync::Arc::new(std::sync::Mutex::new(c))));
            crate::games::plugin(&mut app);
            app.add_plugins(plugin);
            app.finish();
            app.cleanup();
            let file = format!("{dir}/{name}.png");
            let _ = std::fs::remove_file(&file);
            // (The shaders of the UI take a second to compile.)
            for i in 0..600 {
                if i == 170 && name == "places-pop" {
                    // In it goes.
                    let sim = app.world().resource::<SharedSim>().0.clone();
                    let mut c = sim.lock().unwrap();
                    c.domain.state.pos = c.places[0].at;
                    c.next_tricks();
                }
                if i == 200 {
                    app.world_mut().spawn(Screenshot::image(image.clone())).observe(save_to_disk(file.clone()));
                }
                if goggles {
                    // Betaflight is there.
                    let sim = app.world().resource::<SharedSim>().0.clone();
                    sim.lock().unwrap().whoop_link.as_mut().unwrap().osd.as_mut().unwrap().take(&[0]);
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

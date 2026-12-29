//! The picture under the prompt of the tricks: a toy craft that flies the trick, seen from outside,
//! between two sticks that show where to hold yours. From the cockpit no line in the sky can show a
//! flip. It is a part of the overlay (see `overlay`): it only reads the sim.

use crate::SharedSim;
use crate::overlay::{SQUARE, piece};
use crate::sim::Sticks;
use bevy::prelude::*;
use recreation_tricks::{Craft, Demo, Hold, POSES, Pose};
use std::f32::consts::TAU;

const STAGE: Vec2 = Vec2::new(210.0, 146.0);
/// The toy is this large (px, from its middle to a tip).
const TOY: f32 = 33.0;
const WELL: f32 = 92.0;
const TARGET: f32 = 28.0;
const DOT: f32 = 12.0;
const PIECES: usize = 110;
/// The sticks count as right this close to where the picture has them.
const RIGHT: f32 = 0.35;

const CREAM: Color = Color::srgb(1.0, 0.98, 0.92);
const RED: Color = Color::srgb(1.0, 0.36, 0.38);
const SUN: Color = Color::srgb(1.0, 0.8, 0.2);
const BELLY: Color = Color::srgb(0.42, 0.68, 1.0);
const GREEN: Color = Color::srgb(0.3, 0.88, 0.5);

#[derive(Component)]
pub struct Card;
#[derive(Component)]
pub struct StagePiece(usize);
/// Where to hold a stick (0 is the left one).
#[derive(Component)]
pub struct Target(u8);
/// Where the pilot has it.
#[derive(Component)]
pub struct Yours(u8);

pub fn spawn(parent: &mut ChildSpawnerCommands) {
    let card = Node {
        padding: UiRect::all(px(10.0)),
        column_gap: px(10.0),
        align_items: AlignItems::Center,
        border_radius: BorderRadius::all(px(18.0)),
        ..default()
    };
    parent.spawn((Card, card, BackgroundColor(Color::srgba(0.1, 0.12, 0.3, 0.55)), Visibility::Hidden)).with_children(
        |card| {
            well(card, 0);
            card.spawn(Node { width: px(STAGE.x), height: px(STAGE.y), ..default() }).with_children(|stage| {
                for i in 0..PIECES {
                    stage.spawn((
                        StagePiece(i),
                        Node { width: px(SQUARE), height: px(SQUARE), ..corner() },
                        UiTransform::IDENTITY,
                        BackgroundColor(Color::NONE),
                        Visibility::Hidden,
                    ));
                }
            });
            well(card, 1);
        },
    );
}

fn corner() -> Node {
    Node { position_type: PositionType::Absolute, left: px(0.0), top: px(0.0), ..default() }
}

fn well(card: &mut ChildSpawnerCommands, stick: u8) {
    let round = |size: f32| Node {
        width: px(size),
        height: px(size),
        border_radius: BorderRadius::all(percent(50.0)),
        ..corner()
    };
    let well = Node { width: px(WELL), height: px(WELL), border_radius: BorderRadius::all(px(22.0)), ..default() };
    card.spawn((well, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.16)))).with_children(|well| {
        well.spawn((Target(stick), round(TARGET), UiTransform::IDENTITY, BackgroundColor(SUN)));
        well.spawn((Yours(stick), round(DOT), UiTransform::IDENTITY, BackgroundColor(Color::WHITE)));
    });
}

/// Where the eye is: to the right of the toy, a little behind and above it.
fn eye() -> Vec3 {
    Vec3::new(0.8, 0.4, 0.45).normalize()
}

/// A direction on the picture: right and down.
fn flat(p: Vec3) -> Vec2 {
    let right = (-eye()).cross(Vec3::Y).normalize();
    let up = right.cross(-eye());
    Vec2::new(p.dot(right), -p.dot(up))
}

/// Puts the way of a whole trick on the stage: the scale, and what to add (px).
fn fit(way: &[Pose]) -> (f32, Vec2) {
    let (mut low, mut high) = (Vec2::MAX, Vec2::MIN);
    for p in way {
        (low, high) = (low.min(flat(p.at)), high.max(flat(p.at)));
    }
    let room = STAGE - Vec2::splat(2.0 * TOY);
    let scale = (room / (high - low).max(Vec2::splat(1e-3))).min_element().min(40.0);
    (scale, 0.5 * STAGE - 0.5 * (low + high) * scale)
}

/// The lines of the toy, far ones first: from, to (its own axes), how thick (px), and the colour.
/// Its back is yellow and its belly blue, and its pilot's head sticks out of the top.
fn toy(craft: Craft, rot: Quat) -> Vec<(Vec3, Vec3, f32, Color)> {
    let v = Vec3::new;
    let skin = if (rot * Vec3::Y).dot(eye()) > 0.0 { SUN } else { BELLY };
    let mut lines = match craft {
        Craft::Plane => vec![
            (v(0.0, 0.0, -1.0), v(0.0, 0.0, 0.9), 7.0, CREAM),
            (v(-1.1, 0.0, -0.1), v(1.1, 0.0, -0.1), 8.0, skin),
            (v(-0.45, 0.0, 0.85), v(0.45, 0.0, 0.85), 5.0, skin),
            (v(0.0, 0.0, 0.8), v(0.0, 0.45, 0.95), 5.0, RED),
        ],
        Craft::Quad | Craft::Whoop => {
            let mut lines = vec![
                (v(-0.6, 0.0, -0.6), v(0.6, 0.0, 0.6), 5.0, CREAM),
                (v(0.6, 0.0, -0.6), v(-0.6, 0.0, 0.6), 5.0, CREAM),
                (v(0.0, 0.0, -0.35), v(0.0, 0.0, 0.35), 11.0, skin),
            ];
            for (x, z) in [(-0.65, -0.65), (0.65, -0.65), (-0.65, 0.65), (0.65, 0.65)] {
                let at = |i: usize| {
                    let (sin, cos) = (i as f32 / 8.0 * TAU).sin_cos();
                    v(x + 0.42 * cos, 0.08, z + 0.42 * sin)
                };
                // (The front ones are red.)
                let tint = if z < 0.0 { RED } else { skin };
                lines.extend((0..8).map(|i| (at(i), at(i + 1), 4.0, tint)));
            }
            lines
        }
    };
    lines.push((v(0.0, 0.3, -0.2), v(0.0, 0.42, -0.2), 9.0, CREAM));
    let near = |l: &(Vec3, Vec3, f32, Color)| (rot * (l.0 + l.1)).dot(eye());
    lines.sort_by(|a, b| near(a).total_cmp(&near(b)));
    lines
}

/// Which pose the toy is in: it flies its part again and again, with a rest at the end.
fn moment(demo: &Demo, steps: usize, time: f32) -> usize {
    let (first, count, takes) = match demo.step {
        Some(step) => (step * POSES, POSES, 1.0),
        None => (0, steps * POSES, 0.7 * steps as f32),
    };
    let part = (time % (takes + 0.6)) / takes;
    first + ((part * count as f32) as usize).min(count - 1)
}

/// A stick from the middle of its well (-1 to 1, right and down). Mode 2, as on the HUD.
fn stick(stick: u8, hold: Hold, yaw: f32) -> Vec2 {
    match stick {
        0 => Vec2::new(yaw, 1.0 - 2.0 * hold.throttle),
        _ => Vec2::new(hold.roll, hold.pitch),
    }
}

/// Whether the pilot holds the stick as the picture has it.
fn matches(which: u8, picture: Hold, yours: Hold) -> bool {
    stick(which, picture, 0.0).distance(stick(which, yours, 0.0)) < RIGHT
}

fn in_well(at: Vec2, size: f32) -> UiTransform {
    let at = at.clamp(Vec2::NEG_ONE, Vec2::ONE) * 0.5 * (WELL - TARGET) + Vec2::splat(0.5 * (WELL - size));
    UiTransform::from_translation(Val2::px(at.x, at.y))
}

#[allow(clippy::type_complexity)]
pub fn update(
    sim: Res<SharedSim>,
    time: Res<Time>,
    mut card: Single<&mut Visibility, With<Card>>,
    mut pieces: Query<(&StagePiece, &mut UiTransform, &mut BackgroundColor, &mut Visibility), Without<Card>>,
    mut targets: Query<(&Target, &mut UiTransform, &mut BackgroundColor), (Without<StagePiece>, Without<Yours>)>,
    mut yours: Query<(&Yours, &mut UiTransform), Without<StagePiece>>,
    // The way of the trick that is shown, and since when.
    mut shown: Local<Option<(Demo, Vec<Pose>, f32)>>,
) {
    let (demo, sticks) = {
        let c = sim.0.lock().unwrap();
        (c.domain.tricks.as_ref().and_then(|t| t.demo()), c.domain.sticks)
    };
    let Some(demo) = demo else {
        card.set_if_neq(Visibility::Hidden);
        *shown = None;
        return;
    };
    card.set_if_neq(Visibility::Inherited);
    let now = time.elapsed_secs();
    if shown.as_ref().is_none_or(|(d, ..)| *d != demo) {
        *shown = Some((demo, demo.poses().concat(), now));
    }
    let Some((_, way, since)) = shown.as_ref() else { return };
    let moment = moment(&demo, way.len() / POSES, now - since);
    let (pose, (scale, middle)) = (way[moment], fit(way));

    let mut lines: Vec<(Vec2, Vec2, f32, Color)> = vec![];
    // The way as a row of dots: bright where the step goes.
    for (i, p) in way.iter().enumerate().step_by(4) {
        let at = flat(p.at) * scale + middle;
        let part = demo.step.is_none_or(|s| i / POSES == s);
        let tint = CREAM.with_alpha(if part { 0.8 } else { 0.25 });
        lines.push((at - Vec2::X * 1.5, at + Vec2::X * 1.5, 4.0, tint));
    }
    let at = flat(pose.at) * scale + middle;
    let on = |p: Vec3| at + flat(pose.rot * p) * TOY;
    lines.extend(toy(demo.craft, pose.rot).into_iter().map(|(a, b, width, tint)| (on(a), on(b), width, tint)));

    for (i, mut place, mut tint, mut vis) in &mut pieces {
        let Some(&(a, b, width, colour)) = lines.get(i.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        place.set_if_neq(piece(a, b, width));
        tint.set_if_neq(BackgroundColor(colour));
        vis.set_if_neq(Visibility::Inherited);
    }
    let Sticks { roll, pitch, throttle, yaw } = sticks;
    let held = Hold { roll, pitch, throttle };
    for (t, mut place, mut tint) in &mut targets {
        place.set_if_neq(in_well(stick(t.0, pose.hold, 0.0), TARGET));
        tint.set_if_neq(BackgroundColor(if matches(t.0, pose.hold, held) { GREEN } else { SUN }));
    }
    for (y, mut place) in &mut yours {
        place.set_if_neq(in_well(stick(y.0, held, yaw), DOT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every(test: impl Fn(Demo, Vec<Pose>)) {
        for craft in [Craft::Plane, Craft::Quad, Craft::Whoop] {
            for &trick in craft.tricks() {
                let demo = Demo { trick, craft, step: None };
                test(demo, demo.poses().concat());
            }
        }
    }

    /// The toy stays on its stage in every trick, and there are pieces for all of it.
    #[test]
    fn the_toy_stays_on_its_stage() {
        every(|demo, way| {
            let (scale, middle) = fit(&way);
            for p in &way {
                let at = flat(p.at) * scale + middle;
                for (a, ..) in toy(demo.craft, p.rot) {
                    let tip = at + flat(p.rot * a) * TOY;
                    assert!(tip.cmpge(Vec2::splat(-8.0)).all() && tip.cmple(STAGE + 8.0).all(), "{demo:?}: {tip}");
                }
            }
            assert!(way.len().div_ceil(4) + toy(demo.craft, Quat::IDENTITY).len() <= PIECES);
        });
    }

    /// Upside down it shows its belly, and it flies from left to right.
    #[test]
    fn the_toy_shows_which_way_up_it_is() {
        let skins = |rot| toy(Craft::Whoop, rot).iter().map(|l| l.3).collect::<Vec<_>>();
        assert!(skins(Quat::IDENTITY).contains(&SUN) && !skins(Quat::IDENTITY).contains(&BELLY));
        let over = Quat::from_rotation_z(std::f32::consts::PI);
        assert!(skins(over).contains(&BELLY) && !skins(over).contains(&SUN));
        assert!(flat(Vec3::NEG_Z).x > 0.5 && flat(Vec3::Y).y < -0.5);
    }

    /// It flies the step that is next again and again, or all of the trick.
    #[test]
    fn it_flies_the_step_that_is_next() {
        every(|demo, way| {
            let steps = way.len() / POSES;
            for i in 0..200 {
                let t = 0.05 * i as f32;
                assert_eq!(moment(&Demo { step: Some(2), ..demo }, steps, t) / POSES, 2);
                assert!(moment(&demo, steps, t) < way.len());
            }
            assert_eq!(moment(&demo, steps, 0.0), 0);
        });
    }

    /// The target turns green with the pilot's stick on it: back is down, and full throttle is up.
    #[test]
    fn the_sticks_match_the_pilots() {
        let pull = Hold { roll: 0.0, pitch: 1.0, throttle: 0.1 };
        assert_eq!(stick(1, pull, 0.0), Vec2::new(0.0, 1.0));
        assert!(stick(0, Hold { throttle: 1.0, ..pull }, 0.0).y == -1.0);
        assert!(matches(1, pull, Hold { pitch: 0.8, ..pull }));
        assert!(!matches(1, pull, Hold { pitch: 0.2, ..pull }));
        assert!(!matches(0, pull, Hold { throttle: 0.6, ..pull }));
    }
}

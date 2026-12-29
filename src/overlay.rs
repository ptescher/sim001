//! What the games draw over the view, as part of the HUD: a ring round each place that starts a
//! game, the line of the trick to fly, and what to do next. It is drawn on the screen, not in the
//! world, so the world, its light and the other cameras (the ground station's) know nothing of it.

use crate::camera::MainCamera;
use crate::sim::{FlightMode, SimCore};
use crate::theme::{P, alpha, color};
use crate::{SharedSim, SimSet};
use bevy::prelude::*;

/// The straight pieces that the rings and the line are made of.
const PIECES: usize = 224;
const RING: usize = 36;
const WIDTH: f32 = 3.0;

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
                    Node { position_type: PositionType::Absolute, ..default() },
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

/// The node for a straight piece from `a` to `b` on the screen (px): its corner, length and turn.
fn piece(a: Vec2, b: Vec2) -> (Vec2, f32, Rot2) {
    let (mid, d) = ((a + b) * 0.5, b - a);
    // (A little longer than it is, to close the corners.)
    let length = d.length() + 0.5 * WIDTH;
    (mid - Vec2::new(length, WIDTH) * 0.5, length, Rot2::radians(d.y.atan2(d.x)))
}

fn update(
    sim: Res<SharedSim>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    root: Single<&ComputedNode, With<Overlay>>,
    mut pieces: Query<
        (&Piece, &mut Node, &mut UiTransform, &mut BackgroundColor, &mut Visibility),
        (Without<PlaceName>, Without<Prompt>),
    >,
    mut names: Query<(&PlaceName, &mut Text, &mut Node, &mut Visibility), Without<Prompt>>,
    mut said: Single<(&mut Text, &mut Visibility), With<Prompt>>,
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

    let mut lines: Vec<(Vec2, Vec2, Color)> = vec![];
    let mut add = |points: &mut dyn Iterator<Item = Vec3>, tint: Color| {
        let mut last: Option<Vec2> = None;
        for p in points {
            let p = on_screen(p);
            if let (Some(a), Some(b)) = (last, p) {
                lines.push((a, b, tint));
            }
            last = p;
        }
    };
    let places = if c.places_open() { c.places.as_slice() } else { &[] };
    if let Some((_, eye)) = view {
        // Each place is a ball: from anywhere, a ring.
        for p in places {
            let to = (p.at - eye.translation()).normalize_or(Vec3::NEG_Z);
            let (right, up) = to.any_orthonormal_pair();
            let mut ring = (0..=RING).map(|i| {
                let (sin, cos) = (i as f32 / RING as f32 * std::f32::consts::TAU).sin_cos();
                p.at + (right * cos + up * sin) * p.radius
            });
            add(&mut ring, alpha(P.info, 0.8));
        }
    }
    if let Some(line) = c.domain.tricks.as_ref().and_then(|t| t.line()) {
        add(&mut line.into_iter(), alpha(P.caution, 0.85));
    }

    for (piece_of, mut node, mut turn, mut tint, mut vis) in &mut pieces {
        let Some(&(a, b, colour)) = lines.get(piece_of.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let (corner, length, rotation) = piece(a, b);
        (node.left, node.top, node.width, node.height) = (px(corner.x), px(corner.y), px(length), px(WIDTH));
        turn.rotation = rotation;
        tint.0 = colour;
        vis.set_if_neq(Visibility::Inherited);
    }
    for (name, mut text, mut node, mut vis) in &mut names {
        let at = places.get(name.0).and_then(|p| Some((p, on_screen(p.at - Vec3::Y * 1.2 * p.radius)?)));
        let Some((p, at)) = at else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        text.set_if_neq(Text::new(p.start.name()));
        (node.left, node.top) = (px(at.x - 4.0 * p.start.name().len() as f32), px(at.y));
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
        let (corner, length, turn) = piece(Vec2::new(10.0, 10.0), Vec2::new(10.0, 50.0));
        assert_eq!(corner + Vec2::new(length, WIDTH) * 0.5, Vec2::new(10.0, 30.0));
        assert!((length - 41.5).abs() < 1e-3 && (turn.as_degrees() - 90.0).abs() < 1e-3);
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
            let at = if name == "places" {
                Transform::from_translation(pilot).looking_at(pilot + Vec3::new(15.0, 14.0, -60.0), Vec3::Y)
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

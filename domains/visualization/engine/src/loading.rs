//! Loading screen: the world is generated on a background thread while the window stays
//! responsive, then handed to the main thread in stages (assets, then trees in batches),
//! and the ray-traced camera warms up behind the overlay before it fades out.

use crate::Obstacles;
use crate::camera::RenderScale;
use crate::terrain::{self, Plant, Tree};
use crate::terrain_render;
use crate::theme::{P, color};
use crate::vegetation::{self, VegetationBuild, VegetationHandles};
use bevy::prelude::*;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(States, Default, Clone, Copy, Eq, PartialEq, Hash, Debug)]
pub enum AppState {
    #[default]
    Loading,
    Running,
}

/// Everything heavy, produced off the main thread.
pub struct WorldBuild {
    terrain: Vec<terrain_render::Chunk>,
    trees: Vec<Tree>,
    plants: Vec<Plant>,
    obstacles: Arc<simulation_physics::Obstacles>,
    vegetation: VegetationBuild,
    /// The coarse terrain the winter sun's shadows are cast from.
    sun_terrain: Option<(Mesh, crate::shade::ShadeMap)>,
    rooms: Option<crate::rooms::Rooms>,
}

#[derive(Default)]
struct Shared {
    fraction: f32,
    stage: String,
    result: Option<WorldBuild>,
}

#[allow(clippy::large_enum_variant)] // one value, alive for a few seconds
enum Phase {
    /// Background generation running.
    Generating,
    /// Uploading terrain chunks to the GPU, a texel budget per frame.
    Uploading {
        terrain: Vec<terrain_render::Chunk>,
        total: usize,
        trees: Vec<Tree>,
        plants: Vec<Plant>,
        vegetation: Option<VegetationBuild>,
    },
    /// Spawning trees in batches.
    Planting { trees: Vec<Tree>, plants: Vec<Plant>, handles: VegetationHandles, next: usize },
    /// Camera on behind the overlay so pipelines compile and the BVH builds.
    WarmingUp { since: Instant, frames: u32 },
    /// Overlay fading out.
    Fading { since: Instant },
}

#[derive(Resource)]
pub struct Loading {
    shared: Arc<Mutex<Shared>>,
    phase: Phase,
    started: Instant,
    shown_fraction: f32,
}

#[derive(Component)]
struct LoadingRoot;
/// The picture of the place, behind everything; its width over its height.
#[derive(Component)]
struct LoadingPicture(f32);
#[derive(Component)]
struct LoadingBar;
#[derive(Component)]
struct LoadingStage;
#[derive(Component)]
struct LoadingTip;

const TREES_PER_FRAME: usize = 800;
/// The heading of the loading screen: the plane that is flown, or what the view is for.
#[derive(Resource, Clone, Default)]
pub struct Title(pub String);

/// Shown one at a time on the loading screen, five seconds each.
#[derive(Resource, Clone, Default)]
pub struct Tips(pub Vec<&'static str>);

/// What the loading screen has on it. It outlives the screen, for the acceptance tests.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub title: String,
    pub place: String,
    /// A picture of the place fills the screen.
    pub picture: bool,
}

pub fn loading_plugin(app: &mut App) {
    app.init_state::<AppState>().add_systems(Startup, start_loading).add_systems(
        Update,
        (advance_loading, cover_window, update_loading_ui).chain().run_if(resource_exists::<Loading>),
    );
}

fn start_loading(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    title: Res<Title>,
    settings: Res<crate::RenderSettings>,
) {
    let raytracing = settings.raytracing;
    let shared = Arc::new(Mutex::new(Shared { stage: "Starting".into(), ..default() }));
    let worker = shared.clone();
    std::thread::Builder::new()
        .name("world-gen".into())
        .spawn(move || {
            terrain_render::background_priority();
            let set = |f: f32, s: &str| {
                let mut g = worker.lock().unwrap();
                g.fraction = f;
                g.stage = s.to_string();
            };
            set(0.01, &format!("Surveying {}", terrain::site_title()));
            let trees = terrain::trees();
            let plants = terrain::undergrowth();
            let obstacles = terrain::obstacles(&trees, &terrain::buildings());
            let obstacles = Arc::new(simulation_physics::Obstacles::new(obstacles));
            set(0.06, "Baking terrain");
            let terrain = terrain_render::build_terrain(|done, total| {
                set(0.06 + 0.70 * done as f32 / total as f32, &format!("Baking terrain  {done}/{total}"));
            });
            let sun_terrain = crate::field::long_shadows().then(terrain_render::sun_terrain);
            set(0.76, "Lighting the clubhouse");
            let rooms = crate::rooms::build(raytracing);
            let mut step = 0.0;
            let mut vegetation = vegetation::build_vegetation(|stage| {
                step += 1.0;
                set(0.76 + 0.04 * step, stage);
            });
            set(0.86, "Merging the distant forest");
            vegetation.merge_distant(&trees);
            let mut g = worker.lock().unwrap();
            g.fraction = 0.88;
            g.stage = "Uploading to the GPU".into();
            g.result = Some(WorldBuild { terrain, trees, plants, obstacles, vegetation, sun_terrain, rooms });
        })
        .expect("spawn world generation thread");

    commands.insert_resource(Loading {
        shared,
        phase: Phase::Generating,
        started: Instant::now(),
        shown_fraction: 0.0,
    });
    open_screen(&mut commands, &mut images, &title.0);
}

#[allow(clippy::too_many_arguments)]
fn advance_loading(
    mut commands: Commands,
    mut loading: ResMut<Loading>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cards: ResMut<Assets<crate::cards::CardMaterial>>,
    mut impostors: ResMut<Assets<crate::impostor::ImpostorMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut render_scale: ResMut<RenderScale>,
    mut next_state: ResMut<NextState<AppState>>,
    settings: Res<crate::RenderSettings>,
    mut cliff: Local<Option<Handle<StandardMaterial>>>,
) {
    let loading = &mut *loading;
    match &mut loading.phase {
        Phase::Generating => {
            // Keep the ray-traced view tiny while generating: the GPU isn't needed yet.
            render_scale.suspended = true;
            let result = loading.shared.lock().unwrap().result.take();
            if let Some(build) = result {
                commands.insert_resource(Obstacles(build.obstacles));
                if let Some((mesh, shade)) = build.sun_terrain {
                    commands.insert_resource(shade);
                    commands.spawn((
                        Name::new("terrain for the sun's shadows"),
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(materials.add(StandardMaterial::default())),
                        Transform::IDENTITY,
                        bevy::camera::visibility::RenderLayers::layer(crate::field::SUN_ONLY),
                    ));
                }
                if let Some(rooms) = build.rooms {
                    let (m, i) = (&mut materials, &mut images);
                    crate::rooms::spawn(rooms, &mut commands, &mut meshes, m, i, settings.raytracing);
                }
                let total = build.terrain.len();
                loading.phase = Phase::Uploading {
                    terrain: build.terrain.into_iter().rev().collect(),
                    total,
                    trees: build.trees,
                    plants: build.plants,
                    vegetation: Some(build.vegetation),
                };
            }
        }
        Phase::Uploading { terrain, total, trees, plants, vegetation } => {
            // ~6 Mtexels per frame keeps upload hitches small (the centre chunk goes alone).
            let mut budget: u64 = 6_000_000;
            let mut batch = Vec::new();
            while let Some(chunk) = terrain.last() {
                let texels = chunk.color.width() as u64 * chunk.color.height() as u64;
                if !batch.is_empty() && texels > budget {
                    break;
                }
                budget = budget.saturating_sub(texels);
                batch.push(terrain.pop().unwrap());
            }
            terrain_render::spawn_terrain_chunks(
                batch,
                &mut commands,
                &mut meshes,
                &mut materials,
                &mut images,
                &mut cliff,
                settings.raytracing,
            );
            let done = *total - terrain.len();
            set_stage(
                &loading.shared,
                0.88 + 0.02 * done as f32 / *total as f32,
                &format!("Uploading terrain  {done}/{total}"),
            );
            if terrain.is_empty() {
                let mut handles = vegetation::upload_vegetation(
                    vegetation.take().unwrap(),
                    settings.raytracing,
                    &mut commands,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                );
                handles.make_cards(&materials, &mut cards, &mut impostors);
                set_stage(&loading.shared, 0.90, "Planting the forest");
                loading.phase =
                    Phase::Planting { trees: std::mem::take(trees), plants: std::mem::take(plants), handles, next: 0 };
            }
        }
        Phase::Planting { trees, plants, handles, next } => {
            if *next == 0 {
                plant_forest(&mut commands, handles, trees, plants);
            }
            // What the ray tracer sees of every tree (its scene is the whole valley); nothing for
            // the rasterized view, whose trees the layers stream.
            let total = if handles.raytracing() { trees.len() } else { 0 };
            let end = (*next + TREES_PER_FRAME).min(total);
            let rt = vegetation::TreeParts { ray_traced: true, ..default() };
            for (i, tree) in trees.iter().enumerate().take(end).skip(*next) {
                vegetation::spawn_tree(&mut commands, handles, i, tree, rt);
            }
            *next = end.max(1);
            set_stage(
                &loading.shared,
                0.90 + 0.06 * end as f32 / total.max(1) as f32,
                &format!("Planting the forest  {end}/{total}"),
            );
            if end >= total {
                info!("spawned {} trees and {} saplings and shrubs", trees.len(), plants.len());
                commands.insert_resource(handles.clone());
                render_scale.suspended = false;
                set_stage(&loading.shared, 0.97, "Warming up the ray tracer");
                loading.phase = Phase::WarmingUp { since: Instant::now(), frames: 0 };
            }
        }
        Phase::WarmingUp { since, frames } => {
            *frames += 1;
            // Give pipeline compilation and the first BVH builds a moment behind the overlay.
            if *frames > 45 && since.elapsed().as_secs_f32() > 1.5 {
                set_stage(&loading.shared, 1.0, "Ready");
                info!("world ready in {:.1} s", loading.started.elapsed().as_secs_f32());
                next_state.set(AppState::Running);
                loading.phase = Phase::Fading { since: Instant::now() };
            }
        }
        Phase::Fading { .. } => {}
    }
}

/// The forest and the undergrowth as the rasterized view draws them: the distant forest merged by
/// tile, and the trees' own entities streamed in and out round the cameras (`scatter`).
fn plant_forest(commands: &mut Commands, handles: &VegetationHandles, trees: &[Tree], plants: &[Plant]) {
    use crate::scatter::{MergedTile, StreamedLayer};
    use vegetation::{FOREST_TILES, TreeParts};
    for (key, spruce, aspen) in &handles.distant_tiles {
        let centre = FOREST_TILES.centre(*key);
        let tile = MergedTile { centre, shown_beyond: vegetation::FAR_TILES };
        for (mesh, material) in [(spruce, &handles.spruce_distant_mat), (aspen, &handles.aspen_distant_mat)] {
            if let Some(mesh) = mesh {
                commands.spawn((
                    Name::new("distant forest"),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    tile,
                    // Kilometres away: far outside the sun's shadow maps.
                    bevy::light::NotShadowCaster,
                ));
            }
        }
    }
    let trees: Arc<Vec<Tree>> = Arc::new(trees.to_vec());
    let plants: Arc<Vec<Plant>> = Arc::new(plants.to_vec());
    let layer = |parts: TreeParts| -> crate::scatter::SpawnTile {
        let (trees, v) = (trees.clone(), handles.clone());
        Arc::new(move |c: &mut ChildSpawnerCommands, items: &[u32]| {
            for &i in items {
                vegetation::spawn_tree(c, &v, i as usize, &trees[i as usize], parts);
            }
        })
    };
    let points = || trees.iter().map(|t| t.pos);
    let (detail_in, detail_out) = vegetation::DETAIL_STREAM;
    let (far_in, far_out) = vegetation::FAR_STREAM;
    commands.spawn(StreamedLayer::new(
        "forest detail",
        FOREST_TILES,
        points(),
        detail_in,
        detail_out,
        layer(TreeParts { detail: true, ..default() }),
    ));
    commands.spawn(
        StreamedLayer::new(
            "forest crowns",
            FOREST_TILES,
            points(),
            far_in,
            far_out,
            layer(TreeParts { far: true, ..default() }),
        )
        .shown_within(vegetation::FAR_TILES),
    );
    let (v, under) = (handles.clone(), plants.clone());
    let (under_in, under_out) = vegetation::UNDERGROWTH_STREAM;
    commands.spawn(StreamedLayer::new(
        "undergrowth",
        vegetation::UNDERGROWTH_TILES,
        plants.iter().map(|p| p.pos),
        under_in,
        under_out,
        Arc::new(move |c: &mut ChildSpawnerCommands, items: &[u32]| {
            for &i in items {
                vegetation::spawn_plant(c, &v, i as usize, &under[i as usize]);
            }
        }),
    ));
    info!(
        "the forest: {} trees in {} tiles ({} merged far), {} saplings and shrubs",
        trees.len(),
        FOREST_TILES.bucket(points()).len(),
        handles.distant_tiles.len(),
        plants.len()
    );
}

fn set_stage(shared: &Arc<Mutex<Shared>>, f: f32, s: &str) {
    let mut g = shared.lock().unwrap();
    g.fraction = f;
    g.stage = s.to_string();
}

/// The picture as the UI draws it; none if the file is not a picture.
fn decode(jpeg: &[u8]) -> Option<Image> {
    use bevy::asset::RenderAssetUsages;
    match image::load_from_memory(jpeg) {
        Ok(p) => Some(Image::from_dynamic(p, true, RenderAssetUsages::RENDER_WORLD)),
        Err(e) => {
            warn!("the picture of the place: {e}");
            None
        }
    }
}

/// The loading screen, with the picture of the place that is flown.
fn open_screen(commands: &mut Commands, images: &mut Assets<Image>, title: &str) {
    let picture = visualization_world::picture::of_site().and_then(|jpeg| decode(&jpeg)).map(|p| {
        let aspect = p.width() as f32 / p.height() as f32;
        (images.add(p), aspect)
    });
    spawn_loading_ui(commands, title, picture);
}

/// How big a picture of this shape (width over height) is drawn to cover a window, its ends or
/// its top and bottom cut off.
fn cover(window: Vec2, aspect: f32) -> Vec2 {
    let width = window.x.max(window.y * aspect);
    Vec2::new(width, width / aspect)
}

/// Keeps the picture over the whole window, in its own shape, whatever size the window is.
fn cover_window(root: Query<&ComputedNode, With<LoadingRoot>>, mut pictures: Query<(&LoadingPicture, &mut Node)>) {
    let Ok(root) = root.single() else { return };
    let window = root.size() * root.inverse_scale_factor();
    for (picture, mut node) in &mut pictures {
        let size = cover(window, picture.0);
        let corner = (window - size) / 2.0;
        (node.width, node.height) = (px(size.x), px(size.y));
        (node.left, node.top) = (px(corner.x), px(corner.y));
    }
}

fn spawn_loading_ui(commands: &mut Commands, title: &str, picture: Option<(Handle<Image>, f32)>) {
    let text = |size: f32| TextFont { font_size: FontSize::Px(size), ..default() };
    let shown = Shown { title: title.into(), place: terrain::site_title(), picture: picture.is_some() };
    let mut root = commands.spawn((
        LoadingRoot,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100.0),
            height: percent(100.0),
            flex_direction: FlexDirection::Column,
            // Low on the left, so that the picture shows the place.
            justify_content: JustifyContent::FlexEnd,
            align_items: AlignItems::FlexStart,
            padding: UiRect::all(px(56.0)),
            row_gap: px(10.0),
            overflow: Overflow::clip(),
            ..default()
        },
        // Behind the picture, and all there is without one. The attitude indicator's sky and ground either side of the console, in the shared
        // theme's colours (see crate::theme).
        BackgroundGradient::from(LinearGradient::to_bottom(vec![
            color(P.sky).into(),
            color(P.canvas).into(),
            color(P.ground).into(),
        ])),
        GlobalZIndex(i32::MAX - 1),
    ));
    if let Some((image, aspect)) = picture {
        let node = Node { position_type: PositionType::Absolute, ..default() };
        root.with_child((LoadingPicture(aspect), ImageNode::new(image), node));
    }
    root.with_children(|c| {
        // Darkens the picture under the text.
        let clear = color(P.canvas).with_alpha(0.0);
        let half = color(P.canvas).with_alpha(0.72);
        let dark = color(P.canvas).with_alpha(0.94);
        c.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                bottom: px(0.0),
                width: percent(100.0),
                height: px(420.0),
                ..default()
            },
            BackgroundGradient::from(LinearGradient::to_bottom(vec![clear.into(), half.into(), dark.into()])),
        ));
        c.spawn((Text::new(shown.title.clone()), text(44.0), TextColor(color(P.text))));
        c.spawn((Text::new(shown.place.clone()), text(24.0), TextColor(color(P.text))));
        c.spawn((
            Node {
                width: px(520.0),
                height: px(10.0),
                margin: UiRect::top(px(18.0)),
                border_radius: BorderRadius::all(px(5.0)),
                ..default()
            },
            BackgroundColor(color(P.screen)),
            children![(
                LoadingBar,
                Node {
                    width: percent(0.0),
                    height: percent(100.0),
                    border_radius: BorderRadius::all(px(5.0)),
                    ..default()
                },
                BackgroundColor(color(P.ok)),
            )],
        ));
        c.spawn((LoadingStage, Text::new(""), text(15.0), TextColor(color(P.text))));
        c.spawn((
            LoadingTip,
            Text::new(""),
            text(14.0),
            TextColor(color(P.text)),
            Node { margin: UiRect::top(px(8.0)), max_width: px(760.0), ..default() },
        ));
    });
    commands.insert_resource(shown);
}

#[allow(clippy::type_complexity)]
fn update_loading_ui(
    mut commands: Commands,
    time: Res<Time>,
    mut loading: ResMut<Loading>,
    tips: Res<Tips>,
    mut bar: Query<&mut Node, With<LoadingBar>>,
    mut texts: ParamSet<(Query<&mut Text, With<LoadingStage>>, Query<&mut Text, With<LoadingTip>>)>,
    root: Query<Entity, With<LoadingRoot>>,
    mut gradients: Query<&mut BackgroundGradient>,
    mut pictures: Query<&mut ImageNode, With<LoadingPicture>>,
    mut colors: Query<&mut TextColor>,
    children: Query<&Children>,
    mut bgs: Query<&mut BackgroundColor>,
) {
    let (fraction, stage) = {
        let g = loading.shared.lock().unwrap();
        (g.fraction, g.stage.clone())
    };
    // Ease the bar toward the reported progress so it moves smoothly.
    let dt = time.delta_secs().min(0.1);
    loading.shown_fraction += (fraction - loading.shown_fraction) * (1.0 - (-dt * 6.0).exp());
    for mut node in &mut bar {
        node.width = percent(loading.shown_fraction * 100.0);
    }
    for mut t in &mut texts.p0() {
        let elapsed = loading.started.elapsed().as_secs_f32();
        t.0 = format!("{stage}   ({elapsed:.0} s)");
    }
    let tip =
        tips.0.get((loading.started.elapsed().as_secs() / 5) as usize % tips.0.len().max(1)).copied().unwrap_or("");
    for mut t in &mut texts.p1() {
        if t.0 != tip {
            t.0 = tip.to_string();
        }
    }

    // Fade out, then remove the overlay and this resource.
    if let Phase::Fading { since } = loading.phase {
        let a = 1.0 - (since.elapsed().as_secs_f32() / 0.6).clamp(0.0, 1.0);
        for root_e in &root {
            for e in std::iter::once(root_e).chain(children.iter_descendants(root_e)) {
                if let Ok(mut gradient) = gradients.get_mut(e) {
                    for g in &mut gradient.0 {
                        if let Gradient::Linear(g) = g {
                            for stop in &mut g.stops {
                                stop.color = stop.color.with_alpha(stop.color.alpha().min(a));
                            }
                        }
                    }
                }
                if let Ok(mut picture) = pictures.get_mut(e) {
                    picture.color = picture.color.with_alpha(a);
                }
                if let Ok(mut c) = colors.get_mut(e) {
                    c.0 = c.0.with_alpha(c.0.alpha().min(a));
                }
                if let Ok(mut b) = bgs.get_mut(e) {
                    b.0 = b.0.with_alpha(b.0.alpha().min(a));
                }
            }
            if a <= 0.0 {
                commands.entity(root_e).despawn();
                commands.remove_resource::<Loading>();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The loading screen of an app with no window.
    fn screen(title: &str) -> App {
        let mut app = App::new();
        app.insert_resource(Assets::<Image>::default()).insert_resource(Title(title.into()));
        app.add_systems(Startup, |mut commands: Commands, mut images: ResMut<Assets<Image>>, title: Res<Title>| {
            open_screen(&mut commands, &mut images, &title.0);
        });
        app.update();
        app
    }

    #[test]
    fn the_screen_names_the_plane_and_the_place_over_its_picture() {
        let mut app = screen("BETAFPV Air65 II");
        let texts: Vec<String> = app.world_mut().query::<&Text>().iter(app.world()).map(|t| t.0.clone()).collect();
        assert!(texts.contains(&"BETAFPV Air65 II".to_string()), "{texts:?}");
        assert!(texts.contains(&"Alpine Valley".to_string()), "{texts:?}");
        let handle = app.world_mut().query_filtered::<&ImageNode, With<LoadingPicture>>().single(app.world());
        let handle = handle.expect("a picture").image.clone();
        let size = app.world().resource::<Assets<Image>>().get(&handle).expect("its image").size();
        assert_eq!(size.x * 9, size.y * 16);
        let shown = app.world().resource::<Shown>();
        assert_eq!((shown.title.as_str(), shown.picture), ("BETAFPV Air65 II", true));
    }

    #[test]
    fn a_picture_that_cannot_be_read_is_left_out() {
        assert!(decode(b"not a picture").is_none());
    }

    #[test]
    fn the_picture_covers_a_window_of_any_shape() {
        let wide = 16.0 / 9.0;
        for window in [Vec2::new(1600.0, 900.0), Vec2::new(900.0, 900.0), Vec2::new(3440.0, 1440.0)] {
            let size = cover(window, wide);
            assert!(size.x >= window.x - 0.01 && size.y >= window.y - 0.01, "{window} by {size}");
            assert!((size.x / size.y - wide).abs() < 1e-3);
        }
    }
}

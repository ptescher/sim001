//! Many copies of a few meshes spread over the world (a forest, a village's houses, boulders),
//! drawn by tile, so that what they cost follows what is near the cameras and not how many there
//! are.
//!
//! Bevy checks every entity against every view (the camera and each shadow cascade) every frame.
//! Spread one entity a copy over a valley and that check is the frame: the forest's 280 000
//! entities took 30 ms of the CPU's. So copies come in two forms, on the same [`TileGrid`]:
//!
//! - **near, their own entities, only in the tiles round the cameras:** a [`StreamedLayer`] spawns a
//!   tile's entities (as children of one entity for the tile) when a camera comes within
//!   `spawn_within` of the tile's centre, and despawns them beyond `despawn_beyond`. Each copy keeps
//!   its own [`VisibilityRange`](bevy::camera::visibility::VisibilityRange)s for its levels of detail.
//! - **far, one mesh a tile:** [`merge`] bakes a tile's copies into one mesh (in world space, with
//!   each copy's colour in its vertices), drawn as a [`MergedTile`] beyond `shown_beyond`.
//!
//! A layer with `shown_within(r)` and merged tiles with `shown_beyond: r` hand over at the same
//! distance, measured the same way (on the ground, from the tile's centre to the nearest camera):
//! a tile is drawn one way or the other, never both and never neither.

use crate::loading::AppState;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

/// A square grid on the ground (x and z), `size` metres a tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileGrid {
    pub size: f32,
}

impl TileGrid {
    /// The tile a point is in.
    pub fn key(&self, p: Vec3) -> IVec2 {
        (Vec2::new(p.x, p.z) / self.size).floor().as_ivec2()
    }

    /// The centre of a tile, on the ground (x, z).
    pub fn centre(&self, key: IVec2) -> Vec2 {
        (key.as_vec2() + Vec2::splat(0.5)) * self.size
    }

    /// From a tile's centre to its corners (m): how far a copy in it can be from the centre.
    pub fn half_diagonal(&self) -> f32 {
        self.size * std::f32::consts::FRAC_1_SQRT_2
    }

    /// The indices of the points in each tile.
    pub fn bucket(&self, points: impl IntoIterator<Item = Vec3>) -> HashMap<IVec2, Vec<u32>> {
        let mut tiles: HashMap<IVec2, Vec<u32>> = HashMap::new();
        for (i, p) in points.into_iter().enumerate() {
            tiles.entry(self.key(p)).or_default().push(i as u32);
        }
        tiles
    }
}

/// Something entities can be spawned with: [`Commands`], or a parent's children. Lets one function
/// spawn a copy's entities on their own or into a tile.
pub trait Spawner {
    fn put(&mut self, bundle: impl Bundle);
}

impl Spawner for Commands<'_, '_> {
    fn put(&mut self, bundle: impl Bundle) {
        self.spawn(bundle);
    }
}

impl Spawner for ChildSpawnerCommands<'_> {
    fn put(&mut self, bundle: impl Bundle) {
        self.spawn(bundle);
    }
}

/// Spawns the entities of the copies with these indices, into a tile.
pub type SpawnTile = Arc<dyn Fn(&mut ChildSpawnerCommands, &[u32]) + Send + Sync>;

/// Copies whose own entities exist only in the tiles near a camera (see the module's notes).
#[derive(Component)]
pub struct StreamedLayer {
    pub name: &'static str,
    pub grid: TileGrid,
    tiles: HashMap<IVec2, Vec<u32>>,
    /// The tiles that are spawned: their entity, and whether it is shown.
    spawned: HashMap<IVec2, (Entity, bool)>,
    /// A tile's entities are spawned when a camera is within this of its centre (m, on the ground)...
    pub spawn_within: f32,
    /// ...and despawned when every camera is further than this.
    pub despawn_beyond: f32,
    /// If set, a spawned tile is drawn only while a camera is within this (merged tiles take over).
    pub shown_within: Option<f32>,
    /// At most this many tiles spawned a frame once the world is running (all at once while it loads).
    pub tiles_per_frame: usize,
    spawn: SpawnTile,
}

impl StreamedLayer {
    /// A layer of the copies at `points` (by index), spawned by `spawn`.
    pub fn new(
        name: &'static str,
        grid: TileGrid,
        points: impl IntoIterator<Item = Vec3>,
        spawn_within: f32,
        despawn_beyond: f32,
        spawn: SpawnTile,
    ) -> StreamedLayer {
        StreamedLayer {
            name,
            grid,
            tiles: grid.bucket(points),
            spawned: HashMap::new(),
            spawn_within,
            despawn_beyond: despawn_beyond.max(spawn_within),
            shown_within: None,
            tiles_per_frame: 4,
            spawn,
        }
    }

    /// Draws a spawned tile only while a camera is within `r` of it.
    pub fn shown_within(mut self, r: f32) -> StreamedLayer {
        self.shown_within = Some(r);
        self
    }

    /// How many tiles are spawned now.
    pub fn spawned_tiles(&self) -> usize {
        self.spawned.len()
    }

    /// How many tiles have copies.
    pub fn tiles(&self) -> usize {
        self.tiles.len()
    }
}

/// A tile's far copies as one mesh, drawn while every camera is further than `shown_beyond` from
/// the tile's centre.
#[derive(Component, Clone, Copy, Debug)]
pub struct MergedTile {
    pub centre: Vec2,
    pub shown_beyond: f32,
}

/// Where the scene's cameras are, on the ground (x, z).
#[derive(Resource, Default, Debug)]
pub struct ScatterCameras(pub Vec<Vec2>);

impl ScatterCameras {
    /// From a point on the ground to the nearest camera (m); very far with no camera.
    pub fn nearest(&self, at: Vec2) -> f32 {
        self.0.iter().map(|c| c.distance(at)).fold(f32::MAX, f32::min)
    }
}

pub fn scatter_plugin(app: &mut App) {
    app.init_resource::<ScatterCameras>().add_systems(Update, (find_cameras, stream_layers, show_merged).chain());
}

fn find_cameras(cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>, mut spots: ResMut<ScatterCameras>) {
    spots.0.clear();
    spots.0.extend(cameras.iter().filter(|(c, _)| c.is_active).map(|(_, t)| t.translation().xz()));
}

fn stream_layers(
    mut commands: Commands,
    spots: Res<ScatterCameras>,
    state: Option<Res<State<AppState>>>,
    mut layers: Query<&mut StreamedLayer>,
) {
    if spots.0.is_empty() {
        return;
    }
    let loading = state.is_some_and(|s| *s.get() == AppState::Loading);
    for mut layer in &mut layers {
        let layer = &mut *layer;
        // Despawn what is out of reach, and show or hide what stays.
        let grid = layer.grid;
        layer.spawned.retain(|key, (entity, shown)| {
            let d = spots.nearest(grid.centre(*key));
            if d > layer.despawn_beyond {
                commands.entity(*entity).despawn();
                return false;
            }
            let show = layer.shown_within.is_none_or(|r| d <= r);
            if show != *shown {
                *shown = show;
                commands.entity(*entity).insert(if show { Visibility::Inherited } else { Visibility::Hidden });
            }
            true
        });
        // Spawn what has come into reach, nearest first.
        let mut wanted: Vec<(f32, IVec2)> = layer
            .tiles
            .keys()
            .filter(|k| !layer.spawned.contains_key(k))
            .map(|k| (spots.nearest(grid.centre(*k)), *k))
            .filter(|(d, _)| *d < layer.spawn_within)
            .collect();
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let budget = if loading { usize::MAX } else { layer.tiles_per_frame };
        for (d, key) in wanted.into_iter().take(budget) {
            let show = layer.shown_within.is_none_or(|r| d <= r);
            let items = &layer.tiles[&key];
            let spawn = layer.spawn.clone();
            let entity = commands
                .spawn((
                    Name::new(layer.name),
                    Transform::IDENTITY,
                    if show { Visibility::Inherited } else { Visibility::Hidden },
                ))
                .with_children(|c| spawn(c, items))
                .id();
            layer.spawned.insert(key, (entity, show));
        }
    }
}

fn show_merged(spots: Res<ScatterCameras>, mut tiles: Query<(&MergedTile, &mut Visibility)>) {
    if spots.0.is_empty() {
        return;
    }
    for (tile, mut visibility) in &mut tiles {
        let want =
            if spots.nearest(tile.centre) > tile.shown_beyond { Visibility::Inherited } else { Visibility::Hidden };
        visibility.set_if_neq(want);
    }
}

/// One mesh of copies of meshes, each placed by its transform and coloured by its colour (in the
/// vertex colours: a material with a white base colour shows them). The meshes need positions and
/// normals; `None` if there is nothing to merge.
pub fn merge<'a>(parts: impl IntoIterator<Item = (&'a Mesh, Transform, LinearRgba)>) -> Option<Mesh> {
    let (mut positions, mut normals, mut colors, mut indices) = (vec![], vec![], vec![], vec![]);
    for (mesh, transform, color) in parts {
        let Some(VertexAttributeValues::Float32x3(p)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { continue };
        let n = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(n)) => n.clone(),
            _ => vec![[0.0, 1.0, 0.0]; p.len()],
        };
        let affine = transform.compute_affine();
        // Normals go by the inverse transpose, which keeps them square to a stretched surface.
        let normal_matrix = affine.matrix3.inverse().transpose();
        let first = positions.len() as u32;
        positions.extend(p.iter().map(|v| affine.transform_point3(Vec3::from(*v)).to_array()));
        normals.extend(n.iter().map(|v| (normal_matrix * Vec3A::from(*v)).normalize_or_zero().to_array()));
        colors.extend(std::iter::repeat_n(color.to_f32_array(), p.len()));
        match mesh.indices() {
            Some(Indices::U32(i)) => indices.extend(i.iter().map(|i| first + i)),
            Some(Indices::U16(i)) => indices.extend(i.iter().map(|i| first + *i as u32)),
            None => indices.extend(first..first + p.len() as u32),
        }
    }
    if indices.is_empty() {
        return None;
    }
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
            .with_inserted_indices(Indices::U32(indices)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_in_the_tile_whose_square_it_is_in() {
        let g = TileGrid { size: 100.0 };
        assert_eq!(g.key(Vec3::new(50.0, 7.0, 150.0)), IVec2::new(0, 1));
        assert_eq!(g.key(Vec3::new(-1.0, 0.0, -0.5)), IVec2::new(-1, -1));
        assert_eq!(g.centre(IVec2::new(-1, 2)), Vec2::new(-50.0, 250.0));
        let b = g.bucket([Vec3::new(10.0, 0.0, 10.0), Vec3::new(90.0, 0.0, 20.0), Vec3::new(110.0, 0.0, 0.0)]);
        assert_eq!(b[&IVec2::ZERO], vec![0, 1]);
        assert_eq!(b[&IVec2::new(1, 0)], vec![2]);
    }

    /// Merged copies are where their transforms put them, keep their colours, and their normals
    /// still face out of the stretched mesh.
    #[test]
    fn merged_copies_are_placed_coloured_and_still_face_out() {
        let cube = Mesh::from(Cuboid::new(2.0, 2.0, 2.0));
        let red = LinearRgba::rgb(1.0, 0.0, 0.0);
        let blue = LinearRgba::rgb(0.0, 0.0, 1.0);
        let m = merge([
            (&cube, Transform::from_xyz(100.0, 0.0, 0.0), red),
            (&cube, Transform::from_xyz(0.0, 0.0, 50.0).with_scale(Vec3::new(1.0, 4.0, 1.0)), blue),
        ])
        .unwrap();
        let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
        let Some(VertexAttributeValues::Float32x3(n)) = m.attribute(Mesh::ATTRIBUTE_NORMAL) else { panic!() };
        let Some(VertexAttributeValues::Float32x4(c)) = m.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!() };
        assert_eq!(p.len(), 2 * cube.count_vertices());
        assert_eq!(m.indices().unwrap().len(), 2 * cube.indices().unwrap().len());
        let half = cube.count_vertices();
        assert!(p[..half].iter().all(|v| (99.0..=101.0).contains(&v[0])), "the first copy is at x = 100");
        assert!(p[half..].iter().all(|v| (-4.0..=4.0).contains(&v[1]) && (49.0..=51.0).contains(&v[2])));
        assert_eq!(c[0], red.to_f32_array());
        assert_eq!(c[half], blue.to_f32_array());
        assert!(n.iter().all(|v| (Vec3::from(*v).length() - 1.0).abs() < 1e-4), "unit normals");
        assert!(merge(std::iter::empty()).is_none());
    }

    /// A tile is drawn near (its layer) or far (merged), never both and never neither.
    #[test]
    fn a_tile_is_drawn_near_or_far_never_both() {
        let spots = ScatterCameras(vec![Vec2::ZERO]);
        let r = 1000.0;
        for d in [0.0, 999.0, 1000.0, 1000.5, 5000.0] {
            let near = d <= r;
            let far = spots.nearest(Vec2::new(d, 0.0)) > r;
            assert!(near != far, "at {d} m");
        }
    }
}

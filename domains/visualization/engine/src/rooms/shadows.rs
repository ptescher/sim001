//! The lamps' shadows, kept from frame to frame. A lamp throws them six ways round, and each way
//! is the whole house drawn again, but the lamps and the house stand still: what is drawn again is
//! where a drone is or just was, and one way of one lamp in turn, so that nothing stays wrong.
//!
//! Bevy draws them all every frame, and goes on for a lamp that is out. Both are put right in the
//! render world, on the entities it makes for each lamp's six views.

use bevy::camera::primitives::CUBE_MAP_FACES;
use bevy::core_pipeline::schedule::RootNonCameraView;
use bevy::pbr::{ExtractedPointLight, LightEntity, PointAndSpotLightViewEntities, prepare_lights};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;
use bevy::render::{Render, RenderApp, RenderSystems};

/// All six ways, a bit each, in the order of `CUBE_MAP_FACES`.
pub const ALL: u8 = 0b11_1111;

/// Which ways each room lamp's shadows are drawn this frame. Lamps not in it are drawn as Bevy does.
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct Redraw(pub HashMap<Entity, u8>);

/// The ways from a lamp in which a thing is that is at `to` from it, and `reach` about.
pub fn ways(to: Vec3, reach: f32) -> u8 {
    let mut out = 0;
    for (k, f) in CUBE_MAP_FACES.iter().enumerate() {
        let ahead = to.dot(f.target);
        let aside = (to - f.target * ahead).abs().max_element();
        // (A way is as wide as it is far: its edges are at 45 degrees.)
        if aside - ahead <= reach * std::f32::consts::SQRT_2 {
            out |= 1 << k;
        }
    }
    out
}

/// What a lamp's kept shadows show.
#[derive(Default)]
pub struct Kept {
    lit: bool,
    movers: u8,
}

impl Kept {
    /// The ways to draw now, with what moves in `movers` and `turn` the way whose turn it is.
    pub fn draw(&mut self, lit: bool, movers: u8, turn: u8) -> u8 {
        let before = std::mem::replace(self, Kept { lit, movers });
        match (before.lit, lit) {
            (_, false) => 0,
            (false, true) => ALL,
            (true, true) => before.movers | movers | turn,
        }
    }
}

pub struct ShadowsPlugin;

impl Plugin for ShadowsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Redraw>().add_plugins(ExtractResourcePlugin::<Redraw>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app.add_systems(
            Render,
            (
                (free.before(prepare_lights), keep.after(prepare_lights)).in_set(RenderSystems::CreateViews),
                rest.in_set(RenderSystems::PhaseSort),
            ),
        );
    }
}

/// Frees the six views of each lamp that is out.
fn free(
    out: Query<Entity, (With<PointAndSpotLightViewEntities>, Without<ExtractedPointLight>)>,
    mut commands: Commands,
) {
    for lamp in &out {
        commands.entity(lamp).remove::<PointAndSpotLightViewEntities>();
    }
}

/// Bevy sends the GPU the list of what is in every view, drawn or not, which costs more than all
/// else in the rooms. So a view that rests is a view no more once that list is up to date;
/// `prepare_lights` makes it one again in the next frame.
fn rest(
    views: Query<(Entity, &LightEntity), (With<ExtractedView>, Without<RootNonCameraView>)>,
    mut commands: Commands,
) {
    // (The sun's views are drawn with their camera's, and never have that mark.)
    for (view, _) in views.iter().filter(|(_, of)| matches!(of, LightEntity::Point { .. })) {
        commands.entity(view).remove::<ExtractedView>();
    }
}

/// Leaves alone the views that are not to be drawn: their part of the shadow texture stays as it is.
fn keep(
    redraw: Res<Redraw>,
    lights: Query<(Entity, &MainEntity, &ExtractedPointLight, &PointAndSpotLightViewEntities)>,
    mut last: Local<Vec<Entity>>,
    mut commands: Commands,
) {
    // Each light's place in the texture is its place among those that throw shadows: when they are
    // not the same as in the last frame, every one is drawn.
    let mut now: Vec<Entity> = lights.iter().filter(|(_, _, l, _)| l.shadow_maps_enabled).map(|(e, ..)| e).collect();
    now.sort_unstable();
    let same = *last == now;
    *last = now;
    if !same {
        return;
    }
    for (_, main, _, views) in &lights {
        let Some(ways) = redraw.0.get(&main.id()) else { continue };
        for (_, view) in views.iter().enumerate().filter(|(k, _)| ways & (1 << k) == 0) {
            commands.entity(*view).remove::<RootNonCameraView>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::core_pipeline::Core3d;
    use bevy::ecs::schedule::ScheduleLabel;
    use bevy::render::render_resource::TextureFormat;
    use bevy::render::view::RetainedViewEntity;

    #[test]
    fn a_thing_is_in_the_ways_that_see_it() {
        for (k, f) in CUBE_MAP_FACES.iter().enumerate() {
            assert_eq!(ways(f.target * 3.0, 0.1), 1 << k, "straight along {}", f.target);
        }
        assert_eq!(ways(Vec3::new(2.0, 1.95, 0.0), 0.1), 0b00_0101, "over the edge between two");
        assert_eq!(ways(Vec3::new(2.0, 1.5, 0.0), 0.1), 0b00_0001, "clear of the edge");
        assert_eq!(ways(Vec3::new(0.02, 0.0, 0.01), 0.1), ALL, "round the lamp itself");
    }

    #[test]
    fn a_lamp_is_drawn_whole_when_it_comes_on_and_then_where_something_moves() {
        let mut k = Kept::default();
        assert_eq!(k.draw(true, 0b01, 0), ALL);
        assert_eq!(k.draw(true, 0b01, 0), 0b01);
        // It goes from one way to the next: the shadow it left is wiped off, once.
        assert_eq!(k.draw(true, 0b10, 0), 0b11);
        assert_eq!(k.draw(true, 0b00, 0), 0b10);
        assert_eq!(k.draw(true, 0b00, 0), 0);
        assert_eq!(k.draw(true, 0b00, 0b1000), 0b1000, "its turn");
        assert_eq!(k.draw(false, 0b01, 0b1000), 0, "out");
        assert_eq!(k.draw(true, 0, 0), ALL, "on again");
    }

    fn light() -> ExtractedPointLight {
        ExtractedPointLight {
            color: LinearRgba::WHITE,
            intensity: 1.0,
            range: 1.0,
            radius: 0.0,
            transform: GlobalTransform::IDENTITY,
            shadow_maps_enabled: true,
            contact_shadows_enabled: false,
            shadow_depth_bias: 0.0,
            shadow_normal_bias: 0.0,
            shadow_map_near_z: 0.1,
            spot_light_angles: None,
            volumetric: false,
            soft_shadows_enabled: false,
            affects_lightmapped_mesh_diffuse: true,
        }
    }

    /// A render world with a lamp and its six views, as `prepare_lights` leaves them each frame.
    fn lamp(world: &mut World, main: Entity) -> (Entity, Vec<Entity>) {
        let views: Vec<Entity> = (0..6).map(|_| world.spawn(RootNonCameraView(Core3d.intern())).id()).collect();
        let mut of = PointAndSpotLightViewEntities::default();
        of.extend(views.iter().copied());
        (world.spawn((light(), MainEntity::from(main), of)).id(), views)
    }

    #[test]
    fn only_the_ways_asked_for_are_drawn_once_all_were() {
        let mut world = World::new();
        let main = Entity::from_raw_u32(7).unwrap();
        let (_, views) = lamp(&mut world, main);
        world.insert_resource(Redraw([(main, 0b00_0101)].into_iter().collect()));
        let mut s = Schedule::default();
        s.add_systems(keep);
        let drawn = |w: &World| views.iter().map(|v| w.get::<RootNonCameraView>(*v).is_some()).collect::<Vec<_>>();
        // The lamp is new, and so is its place in the texture.
        s.run(&mut world);
        assert_eq!(drawn(&world), [true; 6]);
        s.run(&mut world);
        assert_eq!(drawn(&world), [true, false, true, false, false, false]);
        // Another lamp comes on: the places in the texture are given out anew.
        for v in &views {
            world.entity_mut(*v).insert(RootNonCameraView(Core3d.intern()));
        }
        lamp(&mut world, Entity::from_raw_u32(8).unwrap());
        s.run(&mut world);
        assert_eq!(drawn(&world), [true; 6]);
    }

    #[test]
    fn a_view_that_rests_is_not_made_ready() {
        let mut world = World::new();
        let view = || ExtractedView {
            retained_view_entity: RetainedViewEntity::new(MainEntity::from(Entity::PLACEHOLDER), None, 0),
            clip_from_view: Mat4::IDENTITY,
            world_from_view: GlobalTransform::IDENTITY,
            clip_from_world: None,
            target_format: TextureFormat::Depth32Float,
            viewport: UVec4::ZERO,
            color_grading: default(),
            invert_culling: false,
        };
        let light_entity = Entity::PLACEHOLDER;
        let of_lamp = || LightEntity::Point { light_entity, face_index: 0 };
        let of_sun = LightEntity::Directional { light_entity, cascade_index: 0 };
        let drawn = world.spawn((view(), of_lamp(), RootNonCameraView(Core3d.intern()))).id();
        let rests = world.spawn((view(), of_lamp())).id();
        let sun = world.spawn((view(), of_sun)).id();
        let mut s = Schedule::default();
        s.add_systems(rest);
        s.run(&mut world);
        let ready = [drawn, rests, sun].map(|e| world.get::<ExtractedView>(e).is_some());
        assert_eq!(ready, [true, false, true]);
    }

    #[test]
    fn a_lamp_that_goes_out_leaves_no_views_behind() {
        let mut world = World::new();
        let (lamp, _) = lamp(&mut world, Entity::from_raw_u32(7).unwrap());
        let mut s = Schedule::default();
        s.add_systems(free);
        s.run(&mut world);
        assert!(world.get::<PointAndSpotLightViewEntities>(lamp).is_some(), "it is lit");
        world.entity_mut(lamp).remove::<ExtractedPointLight>();
        s.run(&mut world);
        assert!(world.get::<PointAndSpotLightViewEntities>(lamp).is_none(), "Bevy frees the views with it");
    }
}

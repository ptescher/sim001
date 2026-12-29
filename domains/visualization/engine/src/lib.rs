//! The 3D view: terrain, vegetation, water, sky, the planes and the cameras that look at them.
//!
//! The engine draws a [`Scene`] and knows nothing of where it comes from. A source writes it
//! every frame, before [`EngineSet::Draw`]:
//!
//! - the simulator, from its flight model (`sim001`);
//! - a real plane, from its MAVLink telemetry (`visualization_telemetry`, `sim001_view`).
//!
//! The same view serves pilots and camera-based systems, so it aims to look like the real
//! thing: see the domain's README for the photo comparison.

// Bevy systems take many parameters and nested queries.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

pub mod building;
pub mod camera;
pub mod capture;
pub mod cards;
pub mod church;
pub mod cityscape;
pub mod cliff;
pub mod clouds;
pub mod impostor;
pub mod lakeside;

pub mod facade;
pub mod farglow;
pub mod farland;
pub mod festive;
pub mod field;
pub mod foam;
pub mod foliage;
pub mod frozen;
pub mod furniture;
pub mod glow;
pub mod grass;
pub mod haze;
pub mod loading;
pub mod mapgen;
pub mod marina;
pub mod meadow;
pub mod mesh_util;
pub mod model;
pub mod mountainside;
pub mod optics;
pub mod outskirts;
pub mod painted;
pub mod paragliding;
pub mod people;
pub mod piste;
pub mod pod;
pub mod prop;
pub mod railway;
pub mod recreation;
pub mod rocks;
pub mod rooftops;
pub mod rooms;
pub mod scatter;
pub mod scenery;
pub mod seawall;
pub mod sensor;
pub mod shade;
pub mod skylight;
pub mod smallparts;
pub mod snow;
pub mod stream;
pub mod streetscape;
pub mod terrain_render;
pub mod theme;
pub mod traffic;
pub mod treegen;
pub mod upscale;
pub mod vegetation;
pub mod village;
pub mod whoop;
pub mod wildlife;

/// The clubhouse as it is built; [`rooms`] draws it.
pub use visualization_world::clubhouse;
pub use visualization_world::{environment, realsite, surface, terrain};

use bevy::light::atmosphere::ScatteringMedium;
use bevy::prelude::*;
use model::PLANES;
use std::sync::Arc;

#[derive(Resource, Clone)]
pub struct RenderSettings {
    /// Bevy Solari (real-time ray tracing); otherwise rasterized lighting with shadow maps.
    pub raytracing: bool,
}

/// Where a plane is and what its moving parts are doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    /// World frame: +X east, +Y up, -Z north, metres from the world origin.
    pub pos: Vec3,
    /// Body to world; the body's nose is -Z, up is +Y.
    pub rot: Quat,
    /// Each lifting surface's deflection (rad), in the aircraft's surface order.
    pub deflection: Vec<f32>,
    /// Each motor's spool, 0 to 1, in the aircraft's motor order.
    pub spool: Vec<f32>,
    /// Each motor's tilt from pointing forward (rad), in the same order; empty for a plane whose
    /// motors don't tilt.
    pub tilt: Vec<f32>,
    /// A crashed plane's props are stopped.
    pub crashed: bool,
    /// It is the tiny whoop (the Air65 II), not a quadcopter the size of the Seeker 3: the view
    /// draws the whoop, and the cameras sit closer.
    pub whoop: bool,
}

/// The planes that the view can draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    T1s,
    Seeker3,
    Whoop,
}

impl Pose {
    /// A quadcopter (the Seeker 3): four lift motors and no lifting surface. The view draws it
    /// instead of the T1-S.
    pub fn is_quad(&self) -> bool {
        self.deflection.is_empty() && self.spool.len() == 4
    }

    /// Which plane to draw for it.
    pub fn look(&self) -> Look {
        match (self.whoop, self.is_quad()) {
            (true, _) => Look::Whoop,
            (false, true) => Look::Seeker3,
            (false, false) => Look::T1s,
        }
    }
}

/// The wind, for the windsock and the clouds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wind {
    /// Where it blows from, radians clockwise from north.
    pub from_dir: f32,
    /// Mean speed, m/s.
    pub speed: f32,
    /// The wind (m/s, the way it blows) at the windsock, gusts and all.
    pub at_sock: Vec3,
}

/// What the engine draws. Slot 0 is the plane the cameras follow; the others are other aircraft
/// (computer pilots, or traffic). An empty slot is not drawn.
#[derive(Resource, Clone, Debug, Default)]
pub struct Scene {
    pub vehicles: [Option<Pose>; PLANES],
    pub wind: Wind,
}

/// What the pilot asked of the cameras this frame. The source sets it before
/// [`EngineSet::Draw`]; the engine clears the one-shot requests after reading them.
#[derive(Resource, Clone, Debug, Default)]
pub struct ViewInput {
    /// Next view: line of sight, chase, nose camera.
    pub cycle: bool,
    /// Switch the line-of-sight auto-zoom on or off.
    pub toggle_auto_zoom: bool,
    /// A radio's view knob (0 to 1), when it has one.
    pub view_knob: Option<f32>,
    /// A radio's zoom knob (0 to 1), when it has one.
    pub zoom_knob: Option<f32>,
}

/// What the world puts in a plane's way, ready once loading is done. A simulation flies into it.
#[derive(Resource, Clone, Debug, Default)]
pub struct Obstacles(pub Arc<simulation_physics::Obstacles>);

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum EngineSet {
    /// The scene's entities follow [`Scene`]: planes, windsock, clouds, cameras, grass.
    Draw,
}

/// The engine: world, sky, planes, cameras and the loading screen.
pub struct EnginePlugin {
    pub raytracing: bool,
    /// The heading of the loading screen: the plane that is flown, or what the view is for.
    pub title: String,
    /// The colour of each plane slot's markings.
    pub liveries: Vec<Color>,
    /// Shown one at a time on the loading screen.
    pub tips: Vec<&'static str>,
}

impl Default for EnginePlugin {
    fn default() -> Self {
        Self { raytracing: false, title: "SIM001".into(), liveries: vec![Color::srgb(1.0, 0.36, 0.05)], tips: vec![] }
    }
}

#[derive(Resource, Clone)]
struct Liveries(Vec<Color>);

impl Plugin for EnginePlugin {
    fn build(&self, app: &mut App) {
        if self.raytracing {
            app.add_plugins((bevy::solari::SolariPlugins, haze::HazePlugin, upscale::TemporalUpscalePlugin));
        }
        app.add_plugins((
            bevy::post_process::auto_exposure::AutoExposurePlugin,
            clouds::CloudsPlugin,
            sensor::SensorPlugin,
        ));
        app.world_mut()
            .resource_mut::<Assets<bevy::post_process::auto_exposure::AutoExposureCompensationCurve>>()
            .insert(&camera::METERING, camera::metering_curve())
            .expect("the metering curve's handle is free");
        app.insert_resource(RenderSettings { raytracing: self.raytracing })
            .insert_resource(Liveries(self.liveries.clone()))
            .insert_resource(loading::Title(self.title.clone()))
            .insert_resource(loading::Tips(self.tips.clone()))
            .insert_resource(ClearColor(Color::BLACK))
            .insert_resource(GlobalAmbientLight::NONE)
            .init_resource::<Scene>()
            .init_resource::<ViewInput>()
            .add_systems(Startup, (setup, grass::setup_grass))
            .add_systems(
                Update,
                (
                    model::sync_plane,
                    field::update_windsock,
                    scenery::animate_scenery,
                    stream::flow,
                    people::move_people,
                    traffic::move_traffic,
                    camera::unpark_main_camera,
                    camera::update_camera,
                    camera::park_main_camera,
                    grass::stream_grass.run_if(in_state(loading::AppState::Running)),
                )
                    .chain()
                    .in_set(EngineSet::Draw),
            );
        let rooms = (rooms::light_rooms, rooms::adapt_cameras).after(camera::park_main_camera);
        app.add_systems(Update, rooms.in_set(EngineSet::Draw));
        app.add_systems(Update, (piste::move_chairs, piste::runs::move_snowcat).in_set(EngineSet::Draw));
        app.add_systems(Update, lakeside::move_lakeside.in_set(EngineSet::Draw));
        app.add_systems(Update, (recreation::move_rounders, recreation::move_sledders).in_set(EngineSet::Draw));
        app.add_systems(Update, railway::move_train.in_set(EngineSet::Draw));
        app.add_systems(Update, paragliding::move_paragliders.in_set(EngineSet::Draw));
        app.add_systems(Update, wildlife::move_wildlife.in_set(EngineSet::Draw));
        camera::camera_plugin(app);
        loading::loading_plugin(app);
        skylight::skylight_plugin(app);
        scatter::scatter_plugin(app);
        cards::cards_plugin(app);
        impostor::impostor_plugin(app);
        farglow::farglow_plugin(app);
        farland::farland_plugin(app);
        snow::snow_plugin(app);
        rooftops::rooftops_plugin(app);
        shade::shade_plugin(app);
        app.add_plugins(rooms::shadows::ShadowsPlugin);
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut media: ResMut<Assets<ScatteringMedium>>,
    settings: Res<RenderSettings>,
    liveries: Res<Liveries>,
    offscreen: Option<Res<camera::UiOffscreen>>,
) {
    field::spawn_world(&mut commands, &mut meshes, &mut materials, &mut images, &mut media, &settings);
    for (i, accent) in liveries.0.iter().take(PLANES).enumerate() {
        model::spawn_plane(&mut commands, &mut meshes, &mut materials, &mut images, i, *accent);
    }
    camera::spawn_camera(&mut commands, &settings, &mut images, offscreen.map(|o| *o));
}

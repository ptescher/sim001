//! The sky's light on the scene, built when the sky changes and kept, not built every frame.
//!
//! Bevy's [`AtmosphereEnvironmentMapLight`] renders the sky into a cubemap and filters it for
//! reflections and ambient light every frame: about 3 ms of the GPU's frame. The sun and the sky do
//! not move here, so once the maps are built the helpers that rebuild them are taken off the camera
//! (its [`GeneratedEnvironmentMapLight`], and Bevy's `AtmosphereEnvironmentMap`, which it does not
//! export and is found by name). The camera keeps the
//! [`EnvironmentMapLight`] with the finished maps, which Bevy then uses as it would a baked one.
//! [`SkyLight::rebuild`] builds them again, for a new sun or a new season.

use crate::loading::AppState;
use bevy::ecs::component::{ComponentId, Components};
use bevy::light::{AtmosphereEnvironmentMapLight, GeneratedEnvironmentMapLight};
use bevy::prelude::*;

/// How long the maps are rebuilt every frame once the world has loaded, before they are kept (s of
/// real time): long enough for the filtering's pipelines to compile and run.
const SETTLE: f32 = 2.0;
/// And at least this many frames.
const SETTLE_FRAMES: u32 = 60;

/// Asks for the sky's light to be built again (the sun or the weather changed).
#[derive(Resource, Default)]
pub struct SkyLight {
    rebuild: bool,
}

impl SkyLight {
    pub fn rebuild(&mut self) {
        self.rebuild = true;
    }
}

/// How long a camera's sky light has been building.
#[derive(Component, Default)]
struct Building {
    seconds: f32,
    frames: u32,
}

pub fn skylight_plugin(app: &mut App) {
    app.init_resource::<SkyLight>().add_systems(Update, keep_sky_light.run_if(in_state(AppState::Running)));
}

#[allow(clippy::type_complexity)]
fn keep_sky_light(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut ask: ResMut<SkyLight>,
    components: &Components,
    mut cameras: Query<(
        Entity,
        &AtmosphereEnvironmentMapLight,
        Has<GeneratedEnvironmentMapLight>,
        Option<&mut Building>,
    )>,
) {
    let rebuild = std::mem::take(&mut ask.rebuild);
    for (entity, light, generating, building) in &mut cameras {
        if rebuild && !generating {
            // Inserting it again sets the generator up again, with new maps.
            commands.entity(entity).insert((light.clone(), Building::default()));
            continue;
        }
        if !generating {
            continue;
        }
        let Some(mut building) = building else {
            commands.entity(entity).insert(Building::default());
            continue;
        };
        building.seconds += time.delta_secs();
        building.frames += 1;
        if building.seconds >= SETTLE && building.frames >= SETTLE_FRAMES {
            let mut e = commands.entity(entity);
            e.remove::<(GeneratedEnvironmentMapLight, Building)>();
            if let Some(id) = atmosphere_map(components) {
                e.remove_by_id(id);
            }
        }
    }
}

/// Bevy's `AtmosphereEnvironmentMap` (the sky's cubemap, rendered every frame while it is on the
/// camera), by its name: Bevy does not export it.
fn atmosphere_map(components: &Components) -> Option<ComponentId> {
    components
        .iter_registered()
        .find(|(_, info)| info.name().to_string().ends_with("::AtmosphereEnvironmentMap"))
        .map(|(id, _)| id)
}

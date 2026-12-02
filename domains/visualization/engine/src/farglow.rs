//! Far windows glow brighter: in an aerial picture of a ski town at blue hour the lit windows
//! bloom into a warm gold cluster, while close up each window shows its own room, some bright,
//! some dim, the amber of the lamps behind the glass. A window a few pixels wide is mostly casing
//! and bars, and the haze lies over it, so the same emissive that reads well at a street's width
//! reads dull from the air.
//!
//! The houses' walls in the dressed village (`festive`) get a material that scales their emissive
//! by the camera's distance: as set up to [`NEAR`] metres, [`BOOST`] times that past [`FAR`], in
//! between a smooth ramp ([`boost`]). Only in the rasterized view: the ray tracer takes the
//! standard material (it sees the windows as lights, and a light that changes with the camera
//! would not be one).

use bevy::asset::embedded_asset;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

/// Up to here the windows glow as their material says (m).
pub const NEAR: f32 = 60.0;
/// From here they glow [`BOOST`] times as bright (m).
pub const FAR: f32 = 130.0;
/// How much brighter the far windows glow.
pub const BOOST: f32 = 5.0;

/// How much brighter a window glows seen from `distance` metres (the shader's ramp).
pub fn boost(distance: f32) -> f32 {
    let t = ((distance - NEAR) / (FAR - NEAR)).clamp(0.0, 1.0);
    1.0 + (BOOST - 1.0) * t * t * (3.0 - 2.0 * t)
}

/// The walls' material: the standard one, its emissive scaled by distance.
pub type FarGlowMaterial = ExtendedMaterial<StandardMaterial, FarGlow>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct FarGlow {
    /// [`NEAR`], [`FAR`], [`BOOST`].
    #[uniform(100)]
    ramp: Vec4,
}

impl Default for FarGlow {
    fn default() -> Self {
        Self { ramp: Vec4::new(NEAR, FAR, BOOST, 0.0) }
    }
}

const SHADER: &str = "embedded://visualization_engine/farglow.wesl";

impl MaterialExtension for FarGlow {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

pub fn farglow_plugin(app: &mut App) {
    embedded_asset!(app, "farglow.wesl");
    app.add_plugins(MaterialPlugin::<FarGlowMaterial>::default());
}

/// Once everything spawned so far is in the world, gives the meshes drawn with any of `walls` the
/// far-glow version of their material instead.
pub fn swap_later(commands: &mut Commands, walls: Vec<Handle<StandardMaterial>>) {
    if walls.is_empty() {
        return;
    }
    commands.queue(move |world: &mut World| {
        let ids: Vec<AssetId<StandardMaterial>> = walls.iter().map(|h| h.id()).collect();
        let mut found = vec![];
        let mut q = world.query::<(Entity, &MeshMaterial3d<StandardMaterial>)>();
        for (e, m) in q.iter(world) {
            if let Some(k) = ids.iter().position(|id| *id == m.0.id()) {
                found.push((e, k));
            }
        }
        let bases: Vec<StandardMaterial> = {
            let std = world.resource::<Assets<StandardMaterial>>();
            walls.iter().map(|h| std.get(h).cloned().expect("a wall material")).collect()
        };
        let swapped: Vec<Handle<FarGlowMaterial>> = {
            let mut far = world.resource_mut::<Assets<FarGlowMaterial>>();
            bases.into_iter().map(|base| far.add(ExtendedMaterial { base, extension: FarGlow::default() })).collect()
        };
        for (e, k) in found {
            world.entity_mut(e).remove::<MeshMaterial3d<StandardMaterial>>().insert(MeshMaterial3d(swapped[k].clone()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Near windows keep their own brightness (so the rooms' variety shows); far off they glow
    /// several times brighter, and the change is a smooth ramp, not a step.
    #[test]
    fn far_windows_glow_brighter_than_near_ones() {
        assert_eq!(boost(2.0), 1.0, "a window at arm's length");
        assert_eq!(boost(NEAR), 1.0, "a window across the street");
        assert!(boost(90.0) > 1.3 && boost(90.0) < BOOST, "{} at 90 m", boost(90.0));
        assert!(boost(300.0) >= 2.5, "from the air: {}", boost(300.0));
        let mut last = 1.0;
        for d in (0..400).map(|i| i as f32) {
            let b = boost(d);
            assert!(b >= last && b - last < 0.12, "{last} to {b} at {d} m");
            last = b;
        }
    }
}

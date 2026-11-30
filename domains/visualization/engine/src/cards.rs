//! Alpha-cut foliage cards (needles and leaves painted on quads), lit once.
//!
//! A card is a quad with a painted texture whose alpha cuts out the leaves. The depth prepass draws
//! it with the cut (it discards the clear texels), so after the prepass the depth buffer holds
//! exactly the leaves. Bevy's main pass draws a masked material with the cut again, and a shader
//! that may discard turns off the GPU's early depth test (and, on Apple's GPUs, its hidden-surface
//! removal): every layer of cards in a crown is fully lit and only then thrown away.
//!
//! A [`CardMaterial`] is a [`StandardMaterial`] whose main pass, when the view has a depth prepass,
//! draws only where its depth equals the prepass's, with no cut: the same leaves, each lit once,
//! with the early depth test on. The prepass and the shadow maps keep the cut. Without a prepass it
//! is a masked material as before.
//!
//! An equal test needs both passes to put a vertex at exactly the same depth, which a shader
//! compiler only promises for an `@invariant` position: [`invariant_position`] marks Bevy's.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline, MeshPipelineKey,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::{Shader, ShaderDefVal, Source};

/// Foliage cards: a [`StandardMaterial`] with `AlphaMode::Mask`, lit once in the main pass.
pub type CardMaterial = ExtendedMaterial<StandardMaterial, Cards>;

/// The extension that makes a [`CardMaterial`]: no data, only how its main pass is drawn.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct Cards {}

/// A card material from its standard one.
pub fn card(base: StandardMaterial) -> CardMaterial {
    ExtendedMaterial { base, extension: Cards {} }
}

/// Whether the main pass skips the cut (`SIM001_CARDS=cut` keeps it, to compare).
fn lit_once() -> bool {
    std::env::var("SIM001_CARDS").map_or(true, |v| v != "cut")
}

impl MaterialExtension for Cards {
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        lit_once_pipeline(descriptor, key.mesh_key);
        Ok(())
    }
}

/// A masked material's main pass, where the view has a depth prepass: drawn only where its depth
/// equals the prepass's, with no cut (`MAY_DISCARD` off). The prepass's pipeline (which the shadow
/// maps use too) keeps the cut.
pub fn lit_once_pipeline(descriptor: &mut RenderPipelineDescriptor, key: MeshPipelineKey) {
    let main = descriptor.label.as_deref().is_none_or(|l| !l.contains("prepass"));
    if main && lit_once() && key.contains(MeshPipelineKey::DEPTH_PREPASS) {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_compare = Some(CompareFunction::Equal);
            depth.depth_write_enabled = Some(false);
        }
        let may_discard: ShaderDefVal = "MAY_DISCARD".into();
        if let Some(fragment) = descriptor.fragment.as_mut() {
            fragment.shader_defs.retain(|d| *d != may_discard);
        }
    }
}

/// The vertex position of Bevy's main pass and prepass, `@invariant`: the two passes then put a
/// card's leaves at the same depth, bit for bit, which the main pass's equal test needs.
fn invariant_position(mut events: MessageReader<AssetEvent<Shader>>, mut shaders: ResMut<Assets<Shader>>) {
    const PLAIN: &str = "@builtin(position) position: vec4<f32>";
    const INVARIANT: &str = "@invariant @builtin(position) position: vec4<f32>";
    for e in events.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = e else { continue };
        let Some(shader) = shaders.get(*id) else { continue };
        let io = shader.path.ends_with("render/forward_io.wesl") || shader.path.ends_with("prepass/io.wesl");
        if !io || !shader.source.as_str().contains(PLAIN) || shader.source.as_str().contains(INVARIANT) {
            continue;
        }
        let Some(mut shader) = shaders.get_mut(*id) else { continue };
        let patched = shader.source.as_str().replace(PLAIN, INVARIANT);
        shader.source = match shader.source {
            Source::Wgsl(_) => Source::Wgsl(patched.into()),
            _ => Source::Wesl(patched.into()),
        };
        debug!("cards: {} has an invariant position", shader.path);
    }
}

pub fn cards_plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<CardMaterial>::default()).add_systems(PreUpdate, invariant_position);
}

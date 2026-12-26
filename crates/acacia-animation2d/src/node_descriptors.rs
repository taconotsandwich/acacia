//! The hand-off that gives the registry what `#[derive(NodeComponent)]` builds
//! for `SpriteAnimator`.
//!
//! Persists `Clip` (the bound clip handle), `Speed`, and `Clock`. The runtime
//! cursor (`time`, `playing`, `finished_pulse`) is **not** persisted —
//! editors save the intent to play, not the cursor. Users start playback
//! explicitly via `play()` once the scene loads. The field list on the
//! component spells all of that out.

use std::sync::Arc;

use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponent, NodeComponentDescriptor, NodeComponentRegistry};

use crate::animator::SpriteAnimator;
use crate::renderer::{SkeletonRenderer, SkeletonShadowCaster};
use crate::skeletal_animator::Animator2D;

/// Register the node descriptor and codecs for [`SpriteAnimator`].
///
/// `#[derive(NodeComponent)]` on the component builds the registration from its
/// field list; this only hands it to the registry. Registering twice overwrites
/// with a value built from the same type, so the call stays idempotent without
/// an early return of its own.
pub fn register_sprite_animator_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SpriteAnimator::node_component_registration());
}

/// Register the node descriptor and codecs for [`Animator2D`].
pub fn register_animator_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(Animator2D::node_component_registration());
}

/// Register the node descriptor and validated codecs for [`SkeletonRenderer`].
pub fn register_skeleton_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    let deserialize = Arc::new(|world: &mut acacia_ecs::World, entity, value: &acacia_binary::Value| {
        let renderer = crate::renderer::component::decode_validated_skeleton_renderer(value)?;
        world.add_component(entity, renderer);
        Ok(())
    });
    let registration = NodeComponentDescriptor::with_component_descriptor(
        SkeletonRenderer::COMPONENT_NAME,
        SkeletonRenderer::component_descriptor(),
        ComponentTypeId::of::<SkeletonRenderer>(),
        deserialize,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let registration = acacia_node::node_component::with_authoring_codecs::<SkeletonRenderer>(registration);
    registry.register_custom(registration);
}

/// Register the node descriptor and codecs for [`SkeletonShadowCaster`].
pub fn register_skeleton_shadow_caster_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SkeletonShadowCaster::node_component_registration());
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;

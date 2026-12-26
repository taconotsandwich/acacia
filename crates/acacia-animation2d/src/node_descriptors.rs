//! The hand-off that gives the registry what `#[derive(NodeComponent)]` builds
//! for `SpriteAnimator`.
//!
//! Persists `Clip` (the bound clip handle), `Speed`, and `Clock`. The runtime
//! cursor (`time`, `playing`, `finished_pulse`) is **not** persisted —
//! editors save the intent to play, not the cursor. Users start playback
//! explicitly via `play()` once the scene loads. The field list on the
//! component spells all of that out.

use acacia_node::NodeComponentRegistry;

use crate::animator::SpriteAnimator;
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

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;

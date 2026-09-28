//! `ParallaxOffset` component + the system that computes it from
//! `ParallaxLayer` markers and the active 2D camera's world position.
//!
//! The parallax system is **non-mutating** against `GlobalTransform2D` — it
//! writes a sidecar `ParallaxOffset` component that the sprite render-feature
//! collect step adds to the sprite's world position when emitting an instance
//! and culling. Sort-derivation (YSort/IsometricSort) reads the *un-offset*
//! position so a parallax background's order doesn't drift with the camera.
//!
//! Children of parallax-tagged entities are not auto-offset; this is an
//! intentional simplification. Compose parallax layers as flat siblings under
//! the camera, not as a parent of decorations.

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_ecs::{Active, Component, Resource};
use glam::Vec2;

use crate::camera_selection::active_camera2d_with_transform;
use crate::sort::ParallaxLayer;

/// World-space offset applied to a parallax-tagged sprite at instance-emit
/// time. Written each tick by `parallax_offset_system`; consumed at collect.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize, Component,
)]
pub struct ParallaxOffset(pub Vec2);

#[derive(Default)]
pub(crate) struct ParallaxOffsetScratch {
    targets: Vec<(Entity, Vec2)>,
}

impl Resource for ParallaxOffsetScratch {}

/// Picks the active 2D camera's world position and writes `ParallaxOffset`
/// for every entity that has both `ParallaxLayer` and `GlobalTransform2D`.
///
/// Active-camera selection uses highest priority, then lowest entity index.
/// With no Camera2D entity in the world the system early-returns without
/// touching components.
pub fn parallax_offset_system(world: &mut World) {
    let parallax_tid = ComponentTypeId::of::<ParallaxLayer>();

    let Some((_, _, camera_transform)) = active_camera2d_with_transform(world) else {
        return;
    };
    let cam_pos = camera_transform.position;

    let mut targets = world
        .get_resource_mut::<ParallaxOffsetScratch>()
        .map_or_else(Vec::new, |scratch| std::mem::take(&mut scratch.targets));
    targets.clear();
    for table in world.archetypes().tables(Active) {
        if !table.has_component(parallax_tid) {
            continue;
        }
        for (_, entity) in table.rows(Active) {
            if !world.is_component_enabled::<ParallaxLayer>(entity) {
                continue;
            }
            let Some(layer) = world
                .get_component::<ParallaxLayer>(entity)
                .map(|layer| *layer)
            else {
                continue;
            };
            targets.push((entity, cam_pos * layer.scroll_factor));
        }
    }
    for (entity, offset) in targets.drain(..) {
        world.add_component(entity, ParallaxOffset(offset));
    }
    if let Some(scratch) = world.get_resource_mut::<ParallaxOffsetScratch>() {
        scratch.targets = targets;
    }
}

#[cfg(test)]
#[path = "tests/parallax/mod.rs"]
mod tests;

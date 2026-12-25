//! `ParallaxOffset` component + the system that computes it from
//! `ParallaxLayer` markers and the active 2D camera's world position.
//!
//! The parallax system is **non-mutating** against `WorldTransform2D` — it
//! writes a sidecar `ParallaxOffset` component that the sprite render-feature
//! collect step adds to the sprite's world position when emitting an instance
//! and culling. Sort-derivation (YSort/IsometricSort) reads the *un-offset*
//! position so a parallax background's order doesn't drift with the camera.
//!
//! Children of parallax-tagged entities are not auto-offset; this is an
//! intentional simplification. Compose parallax layers as flat siblings under
//! the camera, not as a parent of decorations.

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_ecs::{Active, Component, Resource, Without};
use glam::Vec2;

use crate::camera_selection::active_camera_2d_with_transform;
use crate::sort::ParallaxLayer;

/// World-space offset applied to a parallax-tagged sprite at instance-emit
/// time. Written by `parallax_offset_system` when it changes; consumed at
/// collect.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct ParallaxOffset(pub Vec2);

#[derive(Default)]
pub(crate) struct ParallaxOffsetScratch {
    targets: Vec<(Entity, Vec2)>,
    stale: Vec<Entity>,
}

impl Resource for ParallaxOffsetScratch {}

/// Picks the active 2D camera's world position and writes the
/// `ParallaxOffset` of every `ParallaxLayer` entity whose offset it changes.
///
/// Active-camera selection uses highest priority, then lowest entity index.
/// With no Camera2D entity in the world the system removes offsets from
/// entities whose `ParallaxLayer` was removed or disabled and otherwise leaves
/// components untouched.
pub fn parallax_offset_system(world: &mut World) {
    let Some((_, _, camera_transform)) = active_camera_2d_with_transform(world) else {
        remove_stale_parallax_offsets(world);
        return;
    };
    prepare_parallax(world, camera_transform.position());
}

pub(crate) fn remove_stale_parallax_offsets(world: &mut World) {
    let mut stale = world
        .get_resource_mut::<ParallaxOffsetScratch>()
        .map_or_else(Vec::new, |mut scratch| std::mem::take(&mut scratch.stale));
    stale.clear();
    world.query_each::<(Entity, &ParallaxOffset), Active, Without<ParallaxLayer>>(|(entity, _)| {
        stale.push(entity);
    });
    for entity in stale.drain(..) {
        world.remove_component::<ParallaxOffset>(entity);
    }
    if let Some(mut scratch) = world.get_resource_mut::<ParallaxOffsetScratch>() {
        scratch.stale = stale;
    }
}

pub(crate) fn prepare_parallax(world: &mut World, cam_pos: Vec2) {
    remove_stale_parallax_offsets(world);
    let mut targets = world
        .get_resource_mut::<ParallaxOffsetScratch>()
        .map_or_else(Vec::new, |mut scratch| std::mem::take(&mut scratch.targets));
    targets.clear();
    // An offset that already holds these bits is left alone, so a layer under
    // a still camera does not read as changed.
    world.query_each::<(Entity, &ParallaxLayer, Option<&ParallaxOffset>), Active, ()>(|(entity, layer, current)| {
        let offset = cam_pos * (Vec2::ONE - layer.scroll_factor);
        if current.map(|current| bits(current.0)) != Some(bits(offset)) {
            targets.push((entity, offset));
        }
    });
    for (entity, offset) in targets.drain(..) {
        world.add_component(entity, ParallaxOffset(offset));
    }
    if let Some(mut scratch) = world.get_resource_mut::<ParallaxOffsetScratch>() {
        scratch.targets = targets;
    }
}

fn bits(offset: Vec2) -> [u32; 2] {
    offset.to_array().map(f32::to_bits)
}

#[cfg(test)]
#[path = "tests/parallax/mod.rs"]
mod tests;

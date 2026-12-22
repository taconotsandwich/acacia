//! 3D ECS collection helpers for the shared navmesh baker.

use acacia_ecs::{Active, World, WorldTransform3D};
use acacia_navigation::area::NavAreaId;
use glam::{Quat, Vec3};

use crate::bake::{BakeAreaModifier, NavMeshBuilder3D};

use crate::components::NavMeshAreaModifier;

/// Collect 3D area-modifier components and append their world-space volumes
/// to the shared builder.
pub fn add_area_modifiers_from_world(builder: &mut NavMeshBuilder3D, world: &World) {
    let mut collected: Vec<(NavMeshAreaModifier, Option<WorldTransform3D>)> = Vec::new();
    world.query_each::<(&NavMeshAreaModifier, Option<&WorldTransform3D>), Active, ()>(|(modifier, transform)| {
        collected.push((modifier.clone(), transform.cloned()));
    });
    for (modifier, transform) in collected {
        let (position, rotation) = match transform {
            Some(transform) => (transform.position(), transform.rotation()),
            None => (Vec3::ZERO, Quat::IDENTITY),
        };
        builder.add_area_modifier(BakeAreaModifier {
            area: NavAreaId(modifier.area),
            shape: modifier.shape,
            transform_pos: position,
            transform_rot: rotation,
        });
    }
}

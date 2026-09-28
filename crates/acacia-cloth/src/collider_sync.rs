//! Resolve the cloth's referenced colliders into the world-space set the
//! contact stage reads.
//!
//! A [`ClothCapsuleCollider`] names an entity and a shape in that entity's
//! local space. This module turns that pair into the [`CapsuleColliderDef`]
//! the solver consumes, once per simulation tick, so a collider attached to a
//! moving body arrives at the contact stage where the body is now.

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{Active, GlobalTransform3D, World};
use glam::{Affine3A, Vec3};

use crate::cloth_data::{
    CapsuleColliderDef, ClothCapsuleCollider, ClothData, ClothSphereCollider, SphereColliderDef,
};

/// World placement of the entity a collider hangs off, or `None` when that
/// entity is gone.
///
/// An entity that is alive but carries no [`GlobalTransform3D`] has no world
/// placement to speak of, which is exactly the identity: its collider sits
/// where the local shape puts it. A dead one drops out instead, which is what
/// keeps a despawn from leaving a collider frozen in the world forever.
fn placement(world: &World, entity: Entity) -> Option<Affine3A> {
    if !world.is_alive(entity) {
        return None;
    }
    let transform = world
        .get_component::<GlobalTransform3D>(entity)
        .map(|transform| *transform)
        .unwrap_or_else(GlobalTransform3D::identity);
    Some(Affine3A::from_scale_rotation_translation(
        transform.scale,
        transform.rotation,
        transform.position,
    ))
}

/// Carry a collider radius through a transform's scale.
///
/// A capsule and a sphere only survive a scale as themselves when it is
/// uniform, so the radius follows the largest axis: a uniformly scaled body is
/// exact, and a squashed one holds the cloth off its widest extent rather than
/// letting the cloth through the narrow one. Erring outwards is the direction
/// a contact can recover from.
fn scaled_radius(radius: f32, placement: &Affine3A) -> f32 {
    let matrix = placement.matrix3;
    let axis_scales = Vec3::new(
        matrix.x_axis.length(),
        matrix.y_axis.length(),
        matrix.z_axis.length(),
    );
    radius * axis_scales.max_element()
}

/// Place a referenced capsule in world space.
pub fn resolve_capsule(
    collider: &ClothCapsuleCollider,
    placement: &Affine3A,
) -> CapsuleColliderDef {
    CapsuleColliderDef {
        start: placement.transform_point3(collider.start),
        end: placement.transform_point3(collider.end),
        radius: scaled_radius(collider.radius, placement),
    }
}

/// Place a referenced sphere in world space.
pub fn resolve_sphere(collider: &ClothSphereCollider, placement: &Affine3A) -> SphereColliderDef {
    SphereColliderDef {
        center: placement.transform_point3(collider.center),
        radius: scaled_radius(collider.radius, placement),
    }
}

#[derive(Default)]
struct ResolvedColliders {
    capsule_sources: Vec<ClothCapsuleCollider>,
    capsules: Vec<CapsuleColliderDef>,
    sphere_sources: Vec<ClothSphereCollider>,
    spheres: Vec<SphereColliderDef>,
}

/// The world-space set one cloth's references resolve to this tick.
fn resolve_cloth(world: &World, cloth: &ClothData) -> ResolvedColliders {
    let mut resolved = ResolvedColliders::default();
    for collider in &cloth.capsule_colliders {
        let Some(place) = placement(world, collider.entity) else {
            continue;
        };
        resolved.capsule_sources.push(*collider);
        resolved.capsules.push(resolve_capsule(collider, &place));
    }
    for collider in &cloth.sphere_colliders {
        let Some(place) = placement(world, collider.entity) else {
            continue;
        };
        resolved.sphere_sources.push(*collider);
        resolved.spheres.push(resolve_sphere(collider, &place));
    }
    resolved
}

/// Cloths whose resolved set has to be written this tick, with the set.
///
/// A cloth that references nothing and resolved nothing last tick is skipped
/// entirely, so a cloth that never names a collider pays nothing for the pass
/// existing.
fn collect(world: &World) -> Vec<(Entity, ResolvedColliders)> {
    let cloth_tid = ComponentTypeId::of::<ClothData>();
    let mut work = Vec::new();
    for table in world.archetypes().tables(Active) {
        if !table.has_component(cloth_tid) {
            continue;
        }
        for (_, entity) in table.rows(Active) {
            if !world.is_component_enabled::<ClothData>(entity) {
                continue;
            }
            let Some(cloth) = world.get_component::<ClothData>(entity) else {
                continue;
            };
            if cloth.capsule_colliders.is_empty()
                && cloth.sphere_colliders.is_empty()
                && cloth.resolved_capsules.is_empty()
                && cloth.resolved_spheres.is_empty()
            {
                continue;
            }
            work.push((entity, resolve_cloth(world, &cloth)));
        }
    }
    work
}

/// Rebuild every cloth's world-space collider set from its references.
///
/// Runs each simulation tick ahead of the solver, so the contact stage always
/// reads a set that is one resolution old at most. The rebuild is total: a
/// reference that has been removed, or whose entity has been despawned, is
/// absent from the set the solver sees on the very next tick.
pub fn cloth_collider_sync_system(world: &mut World) {
    for (entity, resolved) in collect(world) {
        let Some(cloth) = world.get_component_mut::<ClothData>(entity) else {
            continue;
        };
        let previous_capsules = std::mem::replace(&mut cloth.resolved_capsules, resolved.capsules);
        if cloth.resolved_capsule_sources == resolved.capsule_sources {
            cloth.previous_resolved_capsules = previous_capsules;
        } else {
            cloth.previous_resolved_capsules.clear();
        }
        cloth.resolved_capsule_sources = resolved.capsule_sources;

        let previous_spheres = std::mem::replace(&mut cloth.resolved_spheres, resolved.spheres);
        if cloth.resolved_sphere_sources == resolved.sphere_sources {
            cloth.previous_resolved_spheres = previous_spheres;
        } else {
            cloth.previous_resolved_spheres.clear();
        }
        cloth.resolved_sphere_sources = resolved.sphere_sources;
    }
}

#[cfg(test)]
#[path = "tests/collider_sync/mod.rs"]
mod tests;

//! Resolve the physics colliders a cloth lists into the world-space set the
//! contact stage reads.
//!
//! `Cloth::colliders` names entities that carry a [`Collider3D`]. This
//! module turns each sphere or capsule among them into the
//! [`SphereColliderDef`] or [`CapsuleColliderDef`] the solver consumes, once
//! per simulation tick, so a collider attached to a moving body arrives at the
//! contact stage where the body is now.

use acacia_core::Entity;
use acacia_core::engine::ToGlam;
use acacia_ecs::{Active, World, WorldTransform3D};
use acacia_physics3d::{Collider3D, ColliderShape3D};
use glam::{Affine3A, Vec3};

use crate::cloth_data::{CapsuleColliderDef, Cloth, SphereColliderDef};

/// World placement of a collider's entity.
///
/// An entity that carries no [`WorldTransform3D`] has no world placement to
/// speak of, which is exactly the identity: its collider sits where its offset
/// puts it.
fn placement(world: &World, entity: Entity) -> Affine3A {
    let transform = world
        .get_component::<WorldTransform3D>(entity)
        .map(|transform| *transform)
        .unwrap_or_else(WorldTransform3D::identity);
    Affine3A::from_scale_rotation_translation(
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        transform.position().to_glam(),
    )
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
    let axis_scales = Vec3::new(matrix.x_axis.length(), matrix.y_axis.length(), matrix.z_axis.length());
    radius * axis_scales.max_element()
}

/// Why a listed entity contributed nothing this tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Skip {
    /// The entity is despawned or inactive, or carries no enabled `Collider3D`.
    NoActiveCollider,
    /// The collider's shape is neither a sphere nor a capsule.
    UnsupportedShape,
}

/// A listed collider's shape, placed in world space.
enum Placed {
    Capsule(CapsuleColliderDef),
    Sphere(SphereColliderDef),
}

/// Place the collider of a listed entity in world space.
///
/// Only an enabled `Collider3D` on an active entity counts, the rule the
/// physics sync reads colliders by, and a trigger counts like a solid
/// collider. The offset is a point in the entity's local space, and a capsule
/// lies along the local Y axis, as the physics backend builds it.
fn place(world: &World, entity: Entity) -> Result<Placed, Skip> {
    let row = world
        .query_one::<&Collider3D, Active, ()>(entity)
        .ok_or(Skip::NoActiveCollider)?;
    let collider = row.get();
    let placement = placement(world, entity);
    let offset = collider.offset();
    match *collider.shape() {
        ColliderShape3D::Sphere { radius, .. } => Ok(Placed::Sphere(SphereColliderDef {
            center: placement.transform_point3(offset.to_glam()),
            radius: scaled_radius(radius, &placement),
        })),
        ColliderShape3D::Capsule {
            half_height, radius, ..
        } => {
            let half_axis = Vec3::Y * half_height;
            Ok(Placed::Capsule(CapsuleColliderDef {
                start: placement.transform_point3(offset.to_glam() - half_axis),
                end: placement.transform_point3(offset.to_glam() + half_axis),
                radius: scaled_radius(radius, &placement),
            }))
        }
        _ => Err(Skip::UnsupportedShape),
    }
}

#[derive(Default)]
struct ResolvedColliders {
    capsule_sources: Vec<Entity>,
    capsules: Vec<CapsuleColliderDef>,
    sphere_sources: Vec<Entity>,
    spheres: Vec<SphereColliderDef>,
    skipped: Vec<(Entity, Skip)>,
}

/// The world-space set one cloth's listed colliders resolve to this tick.
fn resolve_cloth(world: &World, cloth: &Cloth) -> ResolvedColliders {
    let mut resolved = ResolvedColliders::default();
    for &entity in &cloth.colliders {
        match place(world, entity) {
            Ok(Placed::Capsule(capsule)) => {
                resolved.capsule_sources.push(entity);
                resolved.capsules.push(capsule);
            }
            Ok(Placed::Sphere(sphere)) => {
                resolved.sphere_sources.push(entity);
                resolved.spheres.push(sphere);
            }
            Err(skip) => resolved.skipped.push((entity, skip)),
        }
    }
    resolved
}

/// Cloths whose resolved set has to be written this tick, with the set.
///
/// A cloth that lists nothing and kept nothing from last tick is skipped
/// entirely, so a cloth that never names a collider pays nothing for the pass
/// existing.
fn collect(world: &World) -> Vec<(Entity, ResolvedColliders)> {
    let mut work = Vec::new();
    world.query_each::<(Entity, &Cloth), Active, ()>(|(entity, cloth)| {
        if cloth.colliders.is_empty()
            && cloth.resolved_capsules.is_empty()
            && cloth.resolved_spheres.is_empty()
            && cloth.skipped_colliders.is_empty()
        {
            return;
        }
        work.push((entity, resolve_cloth(world, cloth)));
    });
    work
}

/// Warn about each listed entity that starts contributing nothing. One that
/// was skipped last tick too has been reported already, so a lasting skip
/// warns once rather than every tick.
fn report_new_skips(cloth: Entity, skipped: &[(Entity, Skip)], skipped_last_tick: &[Entity]) {
    for &(collider, skip) in skipped {
        if skipped_last_tick.contains(&collider) {
            continue;
        }
        match skip {
            Skip::NoActiveCollider => {
                tracing::warn!("cloth {cloth:?} skips collider {collider:?}: it has no enabled Collider3D")
            }
            Skip::UnsupportedShape => {
                tracing::warn!("cloth {cloth:?} skips collider {collider:?}: its Collider3D is not a sphere or capsule")
            }
        }
    }
}

/// Rebuild every cloth's world-space collider set from the entities it lists.
///
/// Runs each simulation tick ahead of the solver, so the contact stage always
/// reads a set that is one resolution old at most. The rebuild is total: an
/// entity that has left the list, been despawned, deactivated, or lost its
/// sphere or capsule collider is absent from the set the solver sees on the
/// very next tick.
pub fn cloth_collider_sync_system(world: &mut World) {
    for (entity, resolved) in collect(world) {
        let Some(mut cloth) = world.get_component_mut::<Cloth>(entity) else {
            continue;
        };
        report_new_skips(entity, &resolved.skipped, &cloth.skipped_colliders);
        cloth.skipped_colliders = resolved.skipped.into_iter().map(|(collider, _)| collider).collect();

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

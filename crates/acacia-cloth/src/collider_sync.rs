//! Resolve the cloth's referenced colliders into the world-space set the
//! contact stage reads.
//!
//! A [`ClothCapsuleCollider`] names an entity and a shape in that entity's
//! local space. This module turns that pair into the [`CapsuleColliderDef`]
//! the solver consumes, once per simulation tick, so a collider attached to a
//! moving body arrives at the contact stage where the body is now.

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{GlobalTransform3D, World};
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
    for table in world.archetypes().tables_iter() {
        if !table.has_component(cloth_tid) {
            continue;
        }
        for entity in table.entities() {
            let Some(cloth) = world.get_component::<ClothData>(*entity) else {
                continue;
            };
            if cloth.capsule_colliders.is_empty()
                && cloth.sphere_colliders.is_empty()
                && cloth.resolved_capsules.is_empty()
                && cloth.resolved_spheres.is_empty()
            {
                continue;
            }
            work.push((*entity, resolve_cloth(world, &cloth)));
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
mod tests {
    use super::*;
    use glam::Quat;
    use std::f32::consts::FRAC_PI_2;

    fn cloth_world() -> World {
        let mut world = World::new();
        world.register_component::<ClothData>("Cloth");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world
    }

    fn at(position: Vec3) -> GlobalTransform3D {
        GlobalTransform3D {
            position,
            ..GlobalTransform3D::identity()
        }
    }

    fn sphere_of(entity: Entity, center: Vec3, radius: f32) -> ClothSphereCollider {
        ClothSphereCollider {
            entity,
            center,
            radius,
        }
    }

    fn spawn_cloth(world: &mut World, cloth: ClothData) -> Entity {
        let entity = world.spawn();
        world.add_component(entity, cloth);
        entity
    }

    fn resolved_spheres(world: &World, cloth: Entity) -> Vec<SphereColliderDef> {
        world
            .get_component::<ClothData>(cloth)
            .expect("the cloth is still alive")
            .resolved_spheres
            .clone()
    }

    #[test]
    fn a_referenced_sphere_resolves_where_its_entity_stands() {
        let mut world = cloth_world();
        let body = world.spawn();
        world.add_component(body, at(Vec3::new(0.0, 2.0, 0.0)));
        let cloth = spawn_cloth(
            &mut world,
            ClothData {
                sphere_colliders: vec![sphere_of(body, Vec3::ZERO, 1.0)],
                ..Default::default()
            },
        );

        cloth_collider_sync_system(&mut world);

        assert_eq!(
            resolved_spheres(&world, cloth),
            vec![SphereColliderDef {
                center: Vec3::new(0.0, 2.0, 0.0),
                radius: 1.0,
            }]
        );
    }

    #[test]
    fn a_referenced_capsule_resolves_where_its_entity_stands() {
        let mut world = cloth_world();
        let body = world.spawn();
        world.add_component(body, at(Vec3::new(1.0, 0.0, 0.0)));
        let cloth = spawn_cloth(
            &mut world,
            ClothData {
                capsule_colliders: vec![ClothCapsuleCollider {
                    entity: body,
                    start: Vec3::new(0.0, -1.0, 0.0),
                    end: Vec3::new(0.0, 1.0, 0.0),
                    radius: 0.5,
                }],
                ..Default::default()
            },
        );

        cloth_collider_sync_system(&mut world);

        let cloth = world.get_component::<ClothData>(cloth).unwrap();
        assert_eq!(
            cloth.resolved_capsules,
            vec![CapsuleColliderDef {
                start: Vec3::new(1.0, -1.0, 0.0),
                end: Vec3::new(1.0, 1.0, 0.0),
                radius: 0.5,
            }]
        );
    }

    /// The defect this whole path exists for: the collider has to be wherever
    /// its entity is *now*, not where it was when the reference was made.
    #[test]
    fn a_collider_follows_the_entity_it_references() {
        let mut world = cloth_world();
        let body = world.spawn();
        world.add_component(body, at(Vec3::ZERO));
        let cloth = spawn_cloth(
            &mut world,
            ClothData {
                sphere_colliders: vec![sphere_of(body, Vec3::ZERO, 1.0)],
                ..Default::default()
            },
        );

        cloth_collider_sync_system(&mut world);
        assert_eq!(resolved_spheres(&world, cloth)[0].center, Vec3::ZERO);

        world.add_component(body, at(Vec3::new(0.0, 3.0, 0.0)));
        cloth_collider_sync_system(&mut world);

        assert_eq!(
            resolved_spheres(&world, cloth)[0].center,
            Vec3::new(0.0, 3.0, 0.0)
        );
    }

    #[test]
    fn replacing_a_collider_resets_its_resolved_history() {
        let mut world = cloth_world();
        let first_body = world.spawn();
        world.add_component(first_body, at(Vec3::ZERO));
        let replacement_body = world.spawn();
        world.add_component(replacement_body, at(Vec3::new(10.0, 0.0, 0.0)));
        let cloth = spawn_cloth(
            &mut world,
            ClothData {
                sphere_colliders: vec![sphere_of(first_body, Vec3::ZERO, 1.0)],
                ..Default::default()
            },
        );

        cloth_collider_sync_system(&mut world);
        world.add_component(first_body, at(Vec3::new(1.0, 0.0, 0.0)));
        cloth_collider_sync_system(&mut world);
        assert_eq!(
            world
                .get_component::<ClothData>(cloth)
                .unwrap()
                .previous_resolved_spheres[0]
                .center,
            Vec3::ZERO
        );

        world
            .get_component_mut::<ClothData>(cloth)
            .unwrap()
            .sphere_colliders[0] = sphere_of(replacement_body, Vec3::ZERO, 1.0);
        cloth_collider_sync_system(&mut world);

        let cloth = world.get_component::<ClothData>(cloth).unwrap();
        assert!(cloth.previous_resolved_spheres.is_empty());
        assert_eq!(cloth.resolved_spheres[0].center, Vec3::new(10.0, 0.0, 0.0));
    }

    /// A quarter turn about Y sends the body's local +Z down its own +X, and
    /// the offset rides along with it.
    #[test]
    fn a_local_shape_composes_with_the_entity_transform() {
        let mut world = cloth_world();
        let body = world.spawn();
        world.add_component(
            body,
            GlobalTransform3D {
                position: Vec3::new(5.0, 0.0, 0.0),
                rotation: Quat::from_rotation_y(FRAC_PI_2),
                scale: Vec3::ONE,
            },
        );
        let cloth = spawn_cloth(
            &mut world,
            ClothData {
                sphere_colliders: vec![sphere_of(body, Vec3::new(0.0, 0.0, 2.0), 1.0)],
                ..Default::default()
            },
        );

        cloth_collider_sync_system(&mut world);

        let resolved = resolved_spheres(&world, cloth);
        assert!(
            resolved[0].center.distance(Vec3::new(7.0, 0.0, 0.0)) < 1e-5,
            "the offset must be rotated then translated, got {}",
            resolved[0].center
        );
        assert_eq!(resolved[0].radius, 1.0);
    }

    #[test]
    fn a_uniform_scale_carries_the_radius() {
        let mut world = cloth_world();
        let body = world.spawn();
        world.add_component(
            body,
            GlobalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::splat(2.0),
            },
        );
        let cloth = spawn_cloth(
            &mut world,
            ClothData {
                sphere_colliders: vec![sphere_of(body, Vec3::new(1.0, 0.0, 0.0), 0.5)],
                ..Default::default()
            },
        );

        cloth_collider_sync_system(&mut world);

        let resolved = resolved_spheres(&world, cloth);
        assert_eq!(resolved[0].center, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(resolved[0].radius, 1.0);
    }

    #[test]
    fn an_entity_without_a_transform_leaves_the_shape_where_it_is() {
        let mut world = cloth_world();
        let body = world.spawn();
        let cloth = spawn_cloth(
            &mut world,
            ClothData {
                sphere_colliders: vec![sphere_of(body, Vec3::new(0.0, 4.0, 0.0), 1.0)],
                ..Default::default()
            },
        );

        cloth_collider_sync_system(&mut world);

        assert_eq!(
            resolved_spheres(&world, cloth),
            vec![SphereColliderDef {
                center: Vec3::new(0.0, 4.0, 0.0),
                radius: 1.0,
            }]
        );
    }

    #[test]
    fn a_despawned_entity_drops_its_collider() {
        let mut world = cloth_world();
        let body = world.spawn();
        world.add_component(body, at(Vec3::ZERO));
        let cloth = spawn_cloth(
            &mut world,
            ClothData {
                sphere_colliders: vec![sphere_of(body, Vec3::ZERO, 1.0)],
                ..Default::default()
            },
        );

        cloth_collider_sync_system(&mut world);
        assert_eq!(resolved_spheres(&world, cloth).len(), 1);

        world.despawn(body);
        cloth_collider_sync_system(&mut world);

        assert!(
            resolved_spheres(&world, cloth).is_empty(),
            "a collider whose entity is gone must leave the contact set"
        );
    }

    #[test]
    fn a_removed_reference_leaves_nothing_resolved() {
        let mut world = cloth_world();
        let body = world.spawn();
        world.add_component(body, at(Vec3::ZERO));
        let cloth = spawn_cloth(
            &mut world,
            ClothData {
                sphere_colliders: vec![sphere_of(body, Vec3::ZERO, 1.0)],
                ..Default::default()
            },
        );

        cloth_collider_sync_system(&mut world);
        assert_eq!(resolved_spheres(&world, cloth).len(), 1);

        world
            .get_component_mut::<ClothData>(cloth)
            .unwrap()
            .sphere_colliders
            .clear();
        cloth_collider_sync_system(&mut world);

        assert!(resolved_spheres(&world, cloth).is_empty());
    }

    #[test]
    fn a_cloth_that_references_nothing_resolves_nothing() {
        let mut world = cloth_world();
        let cloth = spawn_cloth(&mut world, ClothData::default());

        cloth_collider_sync_system(&mut world);

        let cloth = world.get_component::<ClothData>(cloth).unwrap();
        assert!(cloth.resolved_capsules.is_empty());
        assert!(cloth.resolved_spheres.is_empty());
    }
}

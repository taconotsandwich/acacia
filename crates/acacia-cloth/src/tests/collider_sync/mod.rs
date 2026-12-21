use super::*;
use glam::Quat;
use std::f32::consts::FRAC_PI_2;

fn cloth_world() -> World {
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world
}

fn at(position: Vec3) -> WorldTransform3D {
    acacia_ecs::Transform3D::identity()
        .with_local_position(position)
        .to_world()
}

fn sphere_of(entity: Entity, center: Vec3, radius: f32) -> ClothSphereCollider {
    ClothSphereCollider { entity, center, radius }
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

    assert_eq!(resolved_spheres(&world, cloth)[0].center, Vec3::new(0.0, 3.0, 0.0));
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

    world.get_component_mut::<ClothData>(cloth).unwrap().sphere_colliders[0] =
        sphere_of(replacement_body, Vec3::ZERO, 1.0);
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
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vec3::new(5.0, 0.0, 0.0))
            .with_local_rotation(Quat::from_rotation_y(FRAC_PI_2))
            .with_local_scale(Vec3::ONE)
            .to_world(),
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
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vec3::ZERO)
            .with_local_rotation(Quat::IDENTITY)
            .with_local_scale(Vec3::splat(2.0))
            .to_world(),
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

#[test]
fn a_disabled_or_inactive_cloth_resolves_nothing() {
    let mut world = cloth_world();
    let body = world.spawn();
    world.add_component(body, at(Vec3::new(0.0, 2.0, 0.0)));
    let referencing = |world: &mut World| {
        spawn_cloth(
            world,
            ClothData {
                sphere_colliders: vec![sphere_of(body, Vec3::ZERO, 1.0)],
                ..Default::default()
            },
        )
    };
    let disabled = referencing(&mut world);
    world.set_component_enabled::<ClothData>(disabled, false);
    let inactive = referencing(&mut world);
    world.set_active(inactive, false);

    cloth_collider_sync_system(&mut world);

    assert!(resolved_spheres(&world, disabled).is_empty());
    assert!(resolved_spheres(&world, inactive).is_empty());
}

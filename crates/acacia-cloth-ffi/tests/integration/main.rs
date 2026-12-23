//! FFI-surface tests for the cloth component.
//!
//! The entry points validate before they reach for the world pointer, so the
//! rejection cases run without one installed and prove exactly that: an
//! out-of-range or non-finite argument is refused ahead of any component
//! lookup. The collider entry points additionally take a reference to the
//! entity that carries the shape, so two tests install a world and hold what
//! that reference does to the list. One test holds that a valid gravity write
//! lands, and one holds the domain FFI contract: the export table names every
//! `#[unsafe(no_mangle)]` item this crate declares.

use std::path::Path;

use acacia_cloth::{Cloth, engine};
use acacia_cloth_ffi::{
    DOMAIN_FFI_EXPORTS, acacia_cloth_add_capsule_collider, acacia_cloth_add_sphere_collider,
    acacia_cloth_clear_colliders, acacia_cloth_remove_collider, acacia_cloth_set_bend_stiffness,
    acacia_cloth_set_damping, acacia_cloth_set_external_acceleration, acacia_cloth_set_friction,
    acacia_cloth_set_gravity, acacia_cloth_set_self_collision_distance, acacia_cloth_set_solver_frequency,
    acacia_cloth_set_stretch_stiffness, acacia_cloth_set_world_collision_distance,
};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::ffi::access::{ffi_entity, read_world};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::Vec3;

#[test]
fn cloth_ffi_rejects_invalid_values_before_world_access() {
    let entity = FfiEntity(1);

    assert_eq!(
        acacia_cloth_set_stretch_stiffness(entity, f32::NAN),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_bend_stiffness(entity, -0.01),
        StatusCode::InvalidArgument
    );
    assert_eq!(acacia_cloth_set_damping(entity, 1.01), StatusCode::InvalidArgument);
    assert_eq!(
        acacia_cloth_set_external_acceleration(entity, 0.0, f32::INFINITY, 0.0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_friction(entity, f32::NEG_INFINITY),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_gravity(entity, f32::NAN, -9.81, 0.0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_self_collision_distance(entity, f32::NAN),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_world_collision_distance(entity, -0.01),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_set_solver_frequency(entity, 0),
        StatusCode::InvalidArgument
    );
    let collider = FfiEntity(2);
    assert_eq!(
        acacia_cloth_add_capsule_collider(entity, collider, 0.0, 0.0, 0.0, f32::NAN, 0.0, 0.0, 1.0,),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cloth_add_sphere_collider(entity, collider, 0.0, 0.0, 0.0, 0.0),
        StatusCode::InvalidArgument
    );
}

/// A world holding one cloth and two bodies it can be skinned against.
fn cloth_and_two_bodies() -> (World, Entity, Entity, Entity) {
    let mut world = World::new();
    world.register_component::<Cloth>("Cloth");
    let cloth = world.spawn();
    world.add_component(cloth, Cloth::default());
    let first = world.spawn();
    let second = world.spawn();
    (world, cloth, first, second)
}

/// The referenced entity of every collider the cloth carries, capsules first.
fn referenced_entities(cloth: Entity) -> Vec<Entity> {
    read_world(|world| {
        let cloth = world.get_component::<Cloth>(cloth).expect("the cloth is still alive");
        engine::cloth_capsule_colliders(&cloth)
            .iter()
            .map(|capsule| capsule.entity)
            .chain(
                engine::cloth_sphere_colliders(&cloth)
                    .iter()
                    .map(|sphere| sphere.entity),
            )
            .collect()
    })
    .expect("a world pointer is installed")
}

#[test]
fn cloth_colliders_are_removed_by_the_entity_they_reference() {
    let (mut world, cloth, first, second) = cloth_and_two_bodies();
    enter_world(&mut world, |_| {
        let cloth_ffi = ffi_entity(cloth);

        assert_eq!(
            acacia_cloth_add_sphere_collider(cloth_ffi, ffi_entity(first), 0.0, 0.0, 0.0, 1.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_cloth_add_capsule_collider(cloth_ffi, ffi_entity(second), 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.5,),
            StatusCode::Ok
        );
        assert_eq!(referenced_entities(cloth), vec![second, first]);

        assert_eq!(
            acacia_cloth_remove_collider(cloth_ffi, ffi_entity(first)),
            StatusCode::Ok
        );
        assert_eq!(referenced_entities(cloth), vec![second]);

        assert_eq!(acacia_cloth_clear_colliders(cloth_ffi), StatusCode::Ok);
        assert!(referenced_entities(cloth).is_empty());
    })
    .expect("no world is bound");
}

/// A reference to an entity that is not there resolves to nothing on every
/// tick, so the add is refused rather than parked in the list forever.
#[test]
fn cloth_refuses_a_collider_reference_to_a_dead_entity() {
    let (mut world, cloth, first, _second) = cloth_and_two_bodies();
    world.despawn(first);
    enter_world(&mut world, |_| {
        let cloth_ffi = ffi_entity(cloth);

        assert_eq!(
            acacia_cloth_add_sphere_collider(cloth_ffi, ffi_entity(first), 0.0, 0.0, 0.0, 1.0),
            StatusCode::EntityDead
        );
        assert!(referenced_entities(cloth).is_empty());
    })
    .expect("no world is bound");
}

/// A valid gravity write lands on the component the solver reads.
#[test]
fn cloth_gravity_write_lands_on_the_component() {
    let mut world = World::new();
    world.register_component::<Cloth>("Cloth");
    let cloth = world.spawn();
    world.add_component(cloth, Cloth::default());
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_cloth_set_gravity(ffi_entity(cloth), 0.0, -1.62, 0.5),
            StatusCode::Ok
        );
        let gravity = read_world(|world| {
            world
                .get_component::<Cloth>(cloth)
                .expect("the cloth is alive")
                .gravity()
        })
        .expect("a world pointer is installed");
        assert_eq!(gravity, Vec3::new(0.0, -1.62, 0.5));
    })
    .expect("no world is bound");
}

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-cloth-ffi sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered cloth FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "cloth");
}

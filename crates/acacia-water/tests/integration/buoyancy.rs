//! FFI-surface tests for the bodies the water floats.

use std::mem::MaybeUninit;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};
use acacia_water::Buoyancy;
use acacia_water::ffi::{FfiBuoyancy, acacia_water_buoyancy_get, acacia_water_buoyancy_set};

fn world_with_buoyancy() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Buoyancy>("Buoyancy");
    let entity = world.spawn();
    world.add_component(entity, Buoyancy::default());
    (world, entity)
}

fn get(entity: Entity) -> Result<FfiBuoyancy, StatusCode> {
    let mut data = MaybeUninit::uninit();
    match acacia_water_buoyancy_get(FfiEntity::from(entity), Some(&mut data)) {
        // SAFETY: the getter wrote `data` before it returned `Ok`.
        StatusCode::Ok => Ok(unsafe { data.assume_init() }),
        status => Err(status),
    }
}

fn set(entity: Entity, data: FfiBuoyancy) -> StatusCode {
    acacia_water_buoyancy_set(FfiEntity::from(entity), Some(&data))
}

fn hull() -> FfiBuoyancy {
    FfiBuoyancy {
        center: FfiVec3 {
            x: 0.0,
            y: -0.25,
            z: 0.5,
        },
        size: FfiVec3 {
            x: 3.0,
            y: 1.0,
            z: 8.0,
        },
        resolution: 4,
        water_density: 1025.0,
        drag: 0.5,
    }
}

fn stored(world: &World, entity: Entity) -> Option<Buoyancy> {
    world
        .get_component::<Buoyancy>(entity)
        .map(|buoyancy| buoyancy.clone())
}

#[test]
fn buoyancy_ffi_rejects_invalid_values_before_world_access() {
    let entity = FfiEntity(1);
    let base = FfiBuoyancy::from(&Buoyancy::default());
    for invalid in [
        FfiBuoyancy {
            size: FfiVec3 {
                x: 1.0,
                y: 0.0,
                z: 1.0,
            },
            ..base
        },
        FfiBuoyancy {
            resolution: 0,
            ..base
        },
        FfiBuoyancy {
            resolution: 9,
            ..base
        },
        FfiBuoyancy {
            water_density: f32::NAN,
            ..base
        },
        FfiBuoyancy { drag: -1.0, ..base },
    ] {
        assert_eq!(
            acacia_water_buoyancy_set(entity, Some(&invalid)),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        acacia_water_buoyancy_set(entity, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "data: null pointer");
    assert_eq!(
        acacia_water_buoyancy_get(entity, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_data: null pointer");
}

#[test]
fn buoyancy_round_trips_through_the_ffi() {
    let (mut world, entity) = world_with_buoyancy();
    enter_world(&mut world, |_| {
        assert_eq!(get(entity), Ok(FfiBuoyancy::from(&Buoyancy::default())));
        assert_eq!(set(entity, hull()), StatusCode::Ok);
        assert_eq!(get(entity), Ok(hull()));
    })
    .expect("no world is bound");
    assert_eq!(
        stored(&world, entity),
        Some(Buoyancy::try_from(hull()).unwrap())
    );
}

#[test]
fn a_rejected_buoyancy_leaves_the_component_unchanged() {
    let (mut world, entity) = world_with_buoyancy();
    enter_world(&mut world, |_| {
        let shapeless = FfiBuoyancy {
            size: FfiVec3 {
                x: -1.0,
                y: 1.0,
                z: 1.0,
            },
            ..hull()
        };
        assert_eq!(set(entity, shapeless), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
    assert_eq!(stored(&world, entity), Some(Buoyancy::default()));
}

#[test]
fn an_entity_without_a_buoyancy_is_reported() {
    let mut world = World::new();
    world.register_component::<Buoyancy>("Buoyancy");
    let entity = world.spawn();
    let dead = world.spawn();
    world.despawn(dead);
    enter_world(&mut world, |_| {
        assert_eq!(get(entity), Err(StatusCode::ComponentNotFound));
        assert_eq!(set(entity, hull()), StatusCode::ComponentNotFound);
        assert_eq!(get(dead), Err(StatusCode::EntityDead));
        assert_eq!(set(dead, hull()), StatusCode::EntityDead);
    })
    .expect("no world is bound");
    assert!(stored(&world, entity).is_none());
}

#[test]
fn a_deferred_buoyancy_write_reads_through_and_flushes() {
    let (mut world, entity) = world_with_buoyancy();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        assert_eq!(set(entity, hull()), StatusCode::Ok);
        assert_eq!(get(entity), Ok(hull()));
        scope.with_mut(|world| assert_eq!(stored(world, entity), Some(Buoyancy::default())));

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                stored(world, entity),
                Some(Buoyancy::try_from(hull()).unwrap())
            );
        });
    })
    .expect("no world is bound");
}

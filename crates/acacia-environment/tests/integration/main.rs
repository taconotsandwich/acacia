//! FFI-surface tests for the environment components.
//!
//! The atmosphere is read and written whole. A write is validated before it
//! reaches for the world, so the rejection cases run without one installed;
//! the rest install a world, and one runs inside a deferred dispatch to hold
//! that a script reads back what it queued. The last test holds the domain
//! FFI contract: the export table names every `#[no_mangle]` item this crate
//! declares.

use std::path::Path;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_environment::ffi::{
    acacia_environment_atmosphere_get, acacia_environment_atmosphere_set, FfiAtmosphere,
    DOMAIN_FFI_EXPORTS,
};
use acacia_environment::Atmosphere;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

fn world_with_atmosphere() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Atmosphere>("Atmosphere");
    let entity = world.spawn();
    world.add_component(entity, Atmosphere::default());
    (world, entity)
}

fn get(entity: Entity) -> Result<FfiAtmosphere, StatusCode> {
    let mut data = FfiAtmosphere::from(&Atmosphere::default());
    match unsafe { acacia_environment_atmosphere_get(FfiEntity::from(entity), &mut data) } {
        StatusCode::Ok => Ok(data),
        status => Err(status),
    }
}

fn set(entity: Entity, data: FfiAtmosphere) -> StatusCode {
    unsafe { acacia_environment_atmosphere_set(FfiEntity::from(entity), &data) }
}

fn hazy() -> FfiAtmosphere {
    FfiAtmosphere {
        haze: 3.0,
        ground_albedo: FfiVec3 {
            x: 0.1,
            y: 0.2,
            z: 0.3,
        },
        ..FfiAtmosphere::from(&Atmosphere::default())
    }
}

#[test]
fn atmosphere_ffi_rejects_invalid_values_before_world_access() {
    let entity = FfiEntity(1);
    let invalid = FfiAtmosphere {
        thickness: 0.0,
        ..FfiAtmosphere::from(&Atmosphere::default())
    };

    assert_eq!(
        unsafe { acacia_environment_atmosphere_set(entity, &invalid) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_environment_atmosphere_set(entity, std::ptr::null()) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_environment_atmosphere_get(entity, std::ptr::null_mut()) },
        StatusCode::InvalidArgument
    );
}

#[test]
fn atmosphere_round_trips_through_the_ffi() {
    let (mut world, entity) = world_with_atmosphere();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(get(entity), Ok(FfiAtmosphere::from(&Atmosphere::default())));
    assert_eq!(set(entity, hazy()), StatusCode::Ok);
    assert_eq!(get(entity), Ok(hazy()));

    clear_world_ptr();
    assert_eq!(
        world
            .get_component::<Atmosphere>(entity)
            .map(|atmosphere| atmosphere.clone()),
        Some(Atmosphere::from(hazy()))
    );
}

#[test]
fn a_rejected_atmosphere_leaves_the_component_unchanged() {
    let (mut world, entity) = world_with_atmosphere();
    set_world_ptr(&mut world as *mut World);

    let negative_mie = FfiAtmosphere {
        mie: FfiVec3 {
            x: -1.0,
            y: 0.0,
            z: 0.0,
        },
        ..hazy()
    };
    assert_eq!(set(entity, negative_mie), StatusCode::InvalidArgument);

    clear_world_ptr();
    assert_eq!(
        world
            .get_component::<Atmosphere>(entity)
            .map(|atmosphere| atmosphere.clone()),
        Some(Atmosphere::default())
    );
}

#[test]
fn an_entity_without_an_atmosphere_is_reported() {
    let mut world = World::new();
    world.register_component::<Atmosphere>("Atmosphere");
    let entity = world.spawn();
    let dead = world.spawn();
    world.despawn(dead);
    set_world_ptr(&mut world as *mut World);

    assert_eq!(get(entity), Err(StatusCode::ComponentNotFound));
    assert_eq!(set(entity, hazy()), StatusCode::ComponentNotFound);
    assert_eq!(get(dead), Err(StatusCode::EntityDead));
    assert_eq!(set(dead, hazy()), StatusCode::EntityDead);

    clear_world_ptr();
    assert!(world.get_component::<Atmosphere>(entity).is_none());
}

#[test]
fn a_deferred_atmosphere_write_reads_through_and_flushes() {
    let (mut world, entity) = world_with_atmosphere();
    set_world_ptr(&mut world as *mut World);

    enter_deferred();
    begin_script_overlay();

    assert_eq!(set(entity, hazy()), StatusCode::Ok);
    assert_eq!(get(entity), Ok(hazy()));
    assert_eq!(
        world
            .get_component::<Atmosphere>(entity)
            .map(|atmosphere| atmosphere.clone()),
        Some(Atmosphere::default())
    );

    end_script_overlay();
    exit_deferred();
    flush_core_commands(&mut world);

    assert_eq!(
        world
            .get_component::<Atmosphere>(entity)
            .map(|atmosphere| atmosphere.clone()),
        Some(Atmosphere::from(hazy()))
    );
    clear_world_ptr();
}

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[no_mangle]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-environment sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered environment FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "environment");
}

mod medium;

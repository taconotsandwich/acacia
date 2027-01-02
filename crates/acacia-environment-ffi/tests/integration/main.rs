//! FFI-surface tests for the environment components.
//!
//! The atmosphere and the cubemap sky are read and written whole. A write is
//! validated before it reaches for the world, so the rejection cases run without one installed;
//! the rest install a world, and one runs inside a deferred dispatch to hold
//! that a script reads back what it queued. The last test holds the domain
//! FFI contract: the export table names every `#[unsafe(no_mangle)]` item this crate
//! declares.

use std::path::Path;

use acacia_core::{AssetId, AssetRef, Entity};
use acacia_ecs::World;
use acacia_environment::{Atmosphere, SkyCubemap};
use acacia_environment_ffi::{
    DOMAIN_FFI_EXPORTS, FfiAtmosphere, FfiSkyCubemap, acacia_environment_atmosphere_get,
    acacia_environment_atmosphere_set, acacia_environment_sky_cubemap_get, acacia_environment_sky_cubemap_set,
};
use acacia_ffi_abi::Out;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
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
    let mut data = FfiAtmosphere {
        thickness: 0.0,
        ..FfiAtmosphere::from(&Atmosphere::default())
    };
    match acacia_environment_atmosphere_get(FfiEntity::from(entity), Out::from(&mut data)) {
        StatusCode::Ok => Ok(data),
        status => Err(status),
    }
}

fn set(entity: Entity, data: FfiAtmosphere) -> StatusCode {
    acacia_environment_atmosphere_set(FfiEntity::from(entity), Some(&data))
}

fn hazy() -> FfiAtmosphere {
    FfiAtmosphere {
        haze: 3.0,
        ground_albedo: FfiVec3 { x: 0.1, y: 0.2, z: 0.3 },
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
        acacia_environment_atmosphere_set(entity, Some(&invalid)),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_environment_atmosphere_set(entity, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "data: null pointer");
    assert_eq!(
        acacia_environment_atmosphere_get(entity, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_data: null pointer");
}

#[test]
fn atmosphere_round_trips_through_the_ffi() {
    let (mut world, entity) = world_with_atmosphere();
    enter_world(&mut world, |_| {
        assert_eq!(get(entity), Ok(FfiAtmosphere::from(&Atmosphere::default())));
        assert_eq!(set(entity, hazy()), StatusCode::Ok);
        assert_eq!(get(entity), Ok(hazy()));
    })
    .expect("no world is bound");
    assert_eq!(
        world
            .get_component::<Atmosphere>(entity)
            .map(|atmosphere| atmosphere.clone()),
        Some(Atmosphere::try_from(hazy()).unwrap())
    );
}

#[test]
fn a_rejected_atmosphere_leaves_the_component_unchanged() {
    let (mut world, entity) = world_with_atmosphere();
    enter_world(&mut world, |_| {
        let negative_mie = FfiAtmosphere {
            mie: FfiVec3 {
                x: -1.0,
                y: 0.0,
                z: 0.0,
            },
            ..hazy()
        };
        assert_eq!(set(entity, negative_mie), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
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
    enter_world(&mut world, |_| {
        assert_eq!(get(entity), Err(StatusCode::ComponentNotFound));
        assert_eq!(set(entity, hazy()), StatusCode::ComponentNotFound);
        assert_eq!(get(dead), Err(StatusCode::EntityDead));
        assert_eq!(set(dead, hazy()), StatusCode::EntityDead);
    })
    .expect("no world is bound");
    assert!(world.get_component::<Atmosphere>(entity).is_none());
}

#[test]
fn a_deferred_atmosphere_write_reads_through_and_flushes() {
    let (mut world, entity) = world_with_atmosphere();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        assert_eq!(set(entity, hazy()), StatusCode::Ok);
        assert_eq!(get(entity), Ok(hazy()));
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<Atmosphere>(entity)
                    .map(|atmosphere| atmosphere.clone()),
                Some(Atmosphere::default())
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<Atmosphere>(entity)
                    .map(|atmosphere| atmosphere.clone()),
                Some(Atmosphere::try_from(hazy()).unwrap())
            );
        });
    })
    .expect("no world is bound");
}

fn face<T: acacia_core::Asset>(name: &str) -> AssetRef<T> {
    AssetRef::new(AssetId::from_stable_name(&format!("test://sky/{name}")))
}

fn dusk() -> SkyCubemap {
    SkyCubemap::default()
        .with_positive_x(face("px"))
        .with_negative_x(face("nx"))
        .with_positive_y(face("py"))
        .with_negative_y(face("ny"))
        .with_positive_z(face("pz"))
        .with_negative_z(face("nz"))
        .with_luminance(2_500.0)
        .unwrap()
        .with_rotation(0.5)
        .unwrap()
}

fn world_with_sky() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<SkyCubemap>("SkyCubemap");
    let entity = world.spawn();
    world.add_component(entity, SkyCubemap::default());
    (world, entity)
}

fn get_sky(entity: Entity) -> Result<SkyCubemap, StatusCode> {
    let mut data = FfiSkyCubemap {
        luminance: -1.0,
        ..FfiSkyCubemap::from(&SkyCubemap::default())
    };
    match acacia_environment_sky_cubemap_get(FfiEntity::from(entity), Out::from(&mut data)) {
        StatusCode::Ok => Ok(SkyCubemap::try_from(data).unwrap()),
        status => Err(status),
    }
}

fn set_sky(entity: Entity, sky: &SkyCubemap) -> StatusCode {
    let data = FfiSkyCubemap::from(sky);
    acacia_environment_sky_cubemap_set(FfiEntity::from(entity), Some(&data))
}

#[test]
fn an_unset_face_crosses_as_zero_bytes() {
    let data = FfiSkyCubemap::from(&SkyCubemap::default());
    assert_eq!(data.positive_x, [0; 16]);
    assert_eq!(data.negative_z, [0; 16]);
    assert_eq!(SkyCubemap::try_from(data), Ok(SkyCubemap::default()));
}

#[test]
fn sky_cubemap_ffi_rejects_invalid_values_before_world_access() {
    let entity = FfiEntity(1);
    let negative = FfiSkyCubemap {
        luminance: -1.0,
        ..FfiSkyCubemap::from(&dusk())
    };

    assert_eq!(
        acacia_environment_sky_cubemap_set(entity, Some(&negative)),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_environment_sky_cubemap_set(entity, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "data: null pointer");
    assert_eq!(
        acacia_environment_sky_cubemap_get(entity, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_data: null pointer");
}

#[test]
fn sky_cubemap_round_trips_through_the_ffi() {
    let (mut world, entity) = world_with_sky();
    enter_world(&mut world, |_| {
        assert_eq!(get_sky(entity), Ok(SkyCubemap::default()));
        assert_eq!(set_sky(entity, &dusk()), StatusCode::Ok);
        assert_eq!(get_sky(entity), Ok(dusk()));
        let infinite = FfiSkyCubemap {
            luminance: f32::INFINITY,
            ..FfiSkyCubemap::from(&dusk())
        };
        assert_eq!(
            acacia_environment_sky_cubemap_set(FfiEntity::from(entity), Some(&infinite)),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        world.get_component::<SkyCubemap>(entity).map(|sky| sky.clone()),
        Some(dusk())
    );
}

#[test]
fn an_entity_without_a_sky_cubemap_is_reported() {
    let mut world = World::new();
    world.register_component::<SkyCubemap>("SkyCubemap");
    let entity = world.spawn();
    enter_world(&mut world, |_| {
        assert_eq!(get_sky(entity), Err(StatusCode::ComponentNotFound));
        assert_eq!(set_sky(entity, &dusk()), StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
    assert!(world.get_component::<SkyCubemap>(entity).is_none());
}

#[test]
fn a_deferred_sky_cubemap_write_reads_through_and_flushes() {
    let (mut world, entity) = world_with_sky();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        assert_eq!(set_sky(entity, &dusk()), StatusCode::Ok);
        assert_eq!(get_sky(entity), Ok(dusk()));
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<SkyCubemap>(entity).map(|sky| sky.clone()),
                Some(SkyCubemap::default())
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<SkyCubemap>(entity).map(|sky| sky.clone()),
                Some(dusk())
            );
        });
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
        .expect("the acacia-environment-ffi sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered environment FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "environment");
}

mod clouds;
mod medium;

mod fog;

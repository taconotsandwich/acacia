use acacia_core::{AssetId, AssetRef, Entity, Vector2};
use acacia_ecs::World;
use acacia_environment::VolumetricClouds;
use acacia_environment_ffi::{FfiVolumetricClouds, acacia_environment_clouds_get, acacia_environment_clouds_set};
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

fn authored() -> VolumetricClouds {
    VolumetricClouds::default()
        .with_bottom_altitude(800.0)
        .unwrap()
        .with_thickness(3200.0)
        .unwrap()
        .with_coverage(0.8)
        .unwrap()
        .with_cloud_type(0.7)
        .unwrap()
        .with_extinction(0.02)
        .unwrap()
        .with_scattering_albedo(0.95)
        .unwrap()
        .with_wind(Vector2::new(-4.0, 3.0))
        .unwrap()
        .with_weather_map(AssetRef::new(AssetId::from_stable_name("test://clouds/weather")))
        .with_casts_shadows(false)
}

fn get(entity: Entity) -> Result<VolumetricClouds, StatusCode> {
    let mut data = FfiVolumetricClouds {
        coverage: 1.01,
        ..FfiVolumetricClouds::from(&VolumetricClouds::default())
    };
    match acacia_environment_clouds_get(entity.into(), Out::from(&mut data)) {
        StatusCode::Ok => Ok(data.try_into().unwrap()),
        status => Err(status),
    }
}

fn set(entity: Entity, value: &VolumetricClouds) -> StatusCode {
    acacia_environment_clouds_set(entity.into(), Some(&FfiVolumetricClouds::from(value)))
}

#[test]
fn clouds_round_trip_and_rejected_writes_are_atomic() {
    let mut world = World::new();
    world.register_component::<VolumetricClouds>("VolumetricClouds");
    let entity = world.spawn();
    let missing = world.spawn();
    let dead = world.spawn();
    world.despawn(dead);
    world.add_component(entity, VolumetricClouds::default());
    enter_world(&mut world, |_| {
        assert_eq!(get(entity), Ok(VolumetricClouds::default()));
        assert_eq!(set(entity, &authored()), StatusCode::Ok);
        assert_eq!(get(entity), Ok(authored()));
        let invalid = FfiVolumetricClouds {
            coverage: 1.01,
            ..FfiVolumetricClouds::from(&authored())
        };
        assert_eq!(
            acacia_environment_clouds_set(entity.into(), Some(&invalid)),
            StatusCode::InvalidArgument
        );
        assert_eq!(get(entity), Ok(authored()));
        assert_eq!(get(missing), Err(StatusCode::ComponentNotFound));
        assert_eq!(set(missing, &authored()), StatusCode::ComponentNotFound);
        assert_eq!(get(dead), Err(StatusCode::EntityDead));
        assert_eq!(set(dead, &authored()), StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn clouds_deferred_write_reads_through_and_flushes() {
    let mut world = World::new();
    world.register_component::<VolumetricClouds>("VolumetricClouds");
    let entity = world.spawn();
    world.add_component(entity, VolumetricClouds::default());
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        assert_eq!(set(entity, &authored()), StatusCode::Ok);
        assert_eq!(get(entity), Ok(authored()));
        scope.with_mut(|world| {
            assert_eq!(
                *world.get_component::<VolumetricClouds>(entity).unwrap(),
                VolumetricClouds::default()
            );
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        assert_eq!(get(entity), Ok(authored()));
    })
    .expect("no world is bound");
}

#[test]
fn clouds_ffi_checks_pointers_and_boolean_before_world_access() {
    let mut data = FfiVolumetricClouds::from(&VolumetricClouds::default());
    data.casts_shadows = 2;
    assert_eq!(
        acacia_environment_clouds_set(FfiEntity(1), Some(&data)),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "VolumetricClouds casts_shadows must be zero or one");
    assert_eq!(
        acacia_environment_clouds_set(FfiEntity(1), None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "data: null pointer");
    assert_eq!(
        acacia_environment_clouds_get(FfiEntity(1), Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_data: null pointer");
}

#[test]
fn clouds_ffi_layout_preserves_weather_wind_and_shadow_fields() {
    assert_eq!(std::mem::size_of::<FfiVolumetricClouds>(), 52);
    assert_eq!(std::mem::offset_of!(FfiVolumetricClouds, wind), 24);
    assert_eq!(std::mem::offset_of!(FfiVolumetricClouds, weather_map), 32);
    assert_eq!(std::mem::offset_of!(FfiVolumetricClouds, casts_shadows), 48);
}

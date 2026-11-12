use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_environment::VolumetricClouds;
use acacia_environment::ffi::{
    FfiVolumetricClouds, acacia_environment_clouds_get, acacia_environment_clouds_set,
};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

fn authored() -> VolumetricClouds {
    VolumetricClouds {
        bottom_altitude: 800.0,
        thickness: 3200.0,
        coverage: 0.8,
        cloud_type: 0.7,
        extinction: 0.02,
        scattering_albedo: 0.95,
        wind: glam::Vec2::new(-4.0, 3.0),
        weather_map: AssetId::from_stable_name("test://clouds/weather"),
        cast_shadows: false,
    }
}

fn get(entity: Entity) -> Result<VolumetricClouds, StatusCode> {
    let mut data = FfiVolumetricClouds {
        coverage: 1.01,
        ..FfiVolumetricClouds::from(&VolumetricClouds::default())
    };
    match acacia_environment_clouds_get(entity.into(), Out::from(&mut data)) {
        StatusCode::Ok => Ok(data.into()),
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
        let invalid = VolumetricClouds {
            coverage: 1.01,
            ..authored()
        };
        assert_eq!(set(entity, &invalid), StatusCode::InvalidArgument);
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
    data.cast_shadows = 2;
    assert_eq!(
        acacia_environment_clouds_set(FfiEntity(1), Some(&data)),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        peek_last_error(),
        "VolumetricClouds cast_shadows must be zero or one"
    );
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
fn clouds_validate_loaded_scene_fields() {
    assert_eq!(
        serde_json::from_str::<VolumetricClouds>("{}").unwrap(),
        VolumetricClouds::default()
    );
    let clouds = authored();
    let json = serde_json::to_string(&clouds).unwrap();
    assert_eq!(
        serde_json::from_str::<VolumetricClouds>(&json).unwrap(),
        clouds
    );
    for field in ["coverage", "cloud_type", "scattering_albedo"] {
        for value in [-0.01, 1.01] {
            let json = format!("{{\"{field}\":{value}}}");
            assert!(
                serde_json::from_str::<VolumetricClouds>(&json).is_err(),
                "{json}"
            );
        }
    }
    for json in [r#"{"thickness":0}"#, r#"{"extinction":-0.01}"#] {
        assert!(serde_json::from_str::<VolumetricClouds>(json).is_err());
    }
    let mut invalid = clouds.clone();
    invalid.wind.x = f32::NAN;
    assert!(invalid.validate().is_err());
    invalid = clouds.clone();
    invalid.bottom_altitude = f32::INFINITY;
    assert!(invalid.validate().is_err());
    invalid = clouds;
    invalid.bottom_altitude = f32::MAX;
    invalid.thickness = f32::MAX;
    assert!(invalid.validate().is_err());
}

#[test]
fn clouds_authoring_registration_loads_validated_fields() {
    use acacia_api_desc::{ComponentDimension, DescriptorKey, DescriptorRef, FieldType};
    use acacia_app::App;
    use acacia_core::ComponentTypeId;
    use acacia_environment::EnvironmentPlugin;
    use acacia_node::NodeComponentRegistry;

    let mut app = App::new();
    app.add_resource(NodeComponentRegistry::new());
    app.add_plugin(EnvironmentPlugin);
    assert!(
        app.world
            .component_registry()
            .get(ComponentTypeId::of::<VolumetricClouds>())
            .is_some()
    );
    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let descriptor = registry.get_by_name("VolumetricClouds").unwrap();
    assert_eq!(
        descriptor.component_descriptor.dimension,
        ComponentDimension::Requires3D
    );
    let value = acacia_binary::to_value(authored()).unwrap();
    let table = value.as_table().unwrap();
    for field in &descriptor.component_descriptor.fields {
        assert!(table.contains_key(field.name.as_str()));
        if field.name == "weather_map" {
            assert_eq!(
                field.ty,
                FieldType::AssetRef {
                    asset_type: Some(DescriptorRef::new(
                        DescriptorKey::new("acacia.image.texture").unwrap()
                    )),
                }
            );
        }
    }
    assert_eq!(descriptor.component_descriptor.fields.len(), table.len());
    let deserialize = &descriptor.deserialize_fn;
    let entity = app.world.spawn();
    deserialize(&mut app.world, entity, &value).unwrap();
    assert_eq!(
        *app.world.get_component::<VolumetricClouds>(entity).unwrap(),
        authored()
    );
    let mut invalid = table.clone();
    invalid.insert("thickness".into(), acacia_binary::Value::Float(-1.0));
    assert!(
        deserialize(
            &mut app.world,
            entity,
            &acacia_binary::Value::Table(invalid)
        )
        .is_err()
    );
    assert_eq!(
        *app.world.get_component::<VolumetricClouds>(entity).unwrap(),
        authored()
    );
}

#[test]
fn clouds_ffi_layout_preserves_weather_wind_and_shadow_fields() {
    assert_eq!(std::mem::size_of::<FfiVolumetricClouds>(), 52);
    assert_eq!(std::mem::offset_of!(FfiVolumetricClouds, wind), 24);
    assert_eq!(std::mem::offset_of!(FfiVolumetricClouds, weather_map), 32);
    assert_eq!(std::mem::offset_of!(FfiVolumetricClouds, cast_shadows), 48);
}

#[test]
fn clouds_reject_non_finite_fields_but_accept_clear_and_absorbing_layers() {
    for field in [
        "bottom_altitude",
        "thickness",
        "coverage",
        "cloud_type",
        "extinction",
        "scattering_albedo",
        "wind_x",
        "wind_y",
    ] {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut clouds = VolumetricClouds::default();
            match field {
                "bottom_altitude" => clouds.bottom_altitude = value,
                "thickness" => clouds.thickness = value,
                "coverage" => clouds.coverage = value,
                "cloud_type" => clouds.cloud_type = value,
                "extinction" => clouds.extinction = value,
                "scattering_albedo" => clouds.scattering_albedo = value,
                "wind_x" => clouds.wind.x = value,
                "wind_y" => clouds.wind.y = value,
                _ => unreachable!(),
            }
            assert!(clouds.validate().is_err(), "accepted non-finite {field}");
        }
    }
    assert!(
        VolumetricClouds {
            coverage: 0.0,
            cloud_type: 0.0,
            extinction: 0.0,
            scattering_albedo: 0.0,
            ..VolumetricClouds::default()
        }
        .validate()
        .is_ok()
    );
    assert!(
        VolumetricClouds {
            bottom_altitude: f32::MAX,
            thickness: 1.0,
            ..VolumetricClouds::default()
        }
        .validate()
        .is_err()
    );
}

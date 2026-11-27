use acacia_core::AssetId;
use acacia_environment::VolumetricClouds;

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

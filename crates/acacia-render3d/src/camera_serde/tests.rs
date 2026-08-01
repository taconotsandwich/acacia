use super::*;
use acacia_ecs::World;

#[test]
fn camera_enabled_serializes_as_bool() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        Camera3D {
            enabled: false,
            ..Camera3D::default()
        },
    );

    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("Camera3D is present");
    let enabled = value
        .as_table()
        .and_then(|table| table.get("Enabled"))
        .and_then(|value| value.as_bool());

    assert_eq!(enabled, Some(false));
}

#[test]
fn camera_orthographic_framing_round_trips() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        Camera3D {
            projection: Projection::Orthographic {
                left: -6.0,
                right: 6.0,
                bottom: -2.0,
                top: 2.0,
                near: 0.25,
                far: 250.0,
            },
            ..Camera3D::default()
        },
    );

    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("Camera3D is present");
    let table = value.as_table().unwrap();
    assert_eq!(
        table.get("Aspect").and_then(acacia_binary::Value::as_float),
        Some(3.0)
    );
    assert_eq!(
        table
            .get("OrthographicSize")
            .and_then(acacia_binary::Value::as_float),
        Some(4.0)
    );
    assert!(!table.contains_key("Fov"));

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();
    match world.get_component::<Camera3D>(loaded).unwrap().projection {
        Projection::Orthographic {
            left,
            right,
            bottom,
            top,
            near,
            far,
        } => {
            assert_eq!([left, right, bottom, top], [-6.0, 6.0, -2.0, 2.0]);
            assert_eq!([near, far], [0.25, 250.0]);
        }
        Projection::Perspective { .. } => panic!("expected orthographic projection"),
    }
}

#[test]
fn camera_enabled_rejects_integer() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert("Enabled".into(), acacia_binary::Value::Integer(0));

    let result =
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<Camera3D>(entity).is_none());
}

#[test]
#[cfg(feature = "authoring")]
fn culling_mask_field_carries_flags_marker() {
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let field = descriptor
        .component_descriptor
        .fields
        .iter()
        .find(|field| field.name == "CullingMask")
        .expect("CullingMask field descriptor");

    assert_eq!(field.ty, desc::FieldType::U32);
    assert!(
        field
            .attributes
            .iter()
            .any(|attribute| attribute.name == "Flags"),
        "CullingMask must carry the Flags marker so the inspector decodes it \
             as a layer mask instead of a raw u32"
    );
}

#[test]
fn camera_clear_mode_rejects_unknown_value() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert(
        "ClearMode".into(),
        acacia_binary::Value::String("LegacyClear".into()),
    );

    let result =
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<Camera3D>(entity).is_none());
}

#[test]
fn camera_projection_type_rejects_unknown_value() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert(
        "ProjectionType".into(),
        acacia_binary::Value::String("LegacyProjection".into()),
    );

    let result =
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<Camera3D>(entity).is_none());
}

#[test]
fn camera_output_metadata_round_trips() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [0.2, 0.3, 0.4, 1.0],
            render_type: CameraRenderType::Overlay,
            viewport: CameraViewport {
                x: 0.25,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            },
            culling_mask: 0b101,
            target_texture: 42,
            ..Camera3D::default()
        },
    );

    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("Camera3D is present");

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let camera = world.get_component::<Camera3D>(loaded).unwrap();
    assert_eq!(camera.clear_mode, CameraClearMode::SolidColor);
    assert_eq!(camera.clear_color, [0.2, 0.3, 0.4, 1.0]);
    assert_eq!(camera.render_type, CameraRenderType::Overlay);
    assert_eq!(
        camera.viewport,
        CameraViewport {
            x: 0.25,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        }
    );
    assert_eq!(camera.culling_mask, 0b101);
    assert_eq!(camera.target_texture, 42);
}

use acacia_render::camera::ExposureMode;

use super::*;
use crate::{CameraLens, ExposureSettings};

#[test]
fn camera_lens_shutter_and_exposure_mode_round_trip() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    let lens = CameraLens::default()
        .with_field_of_view(0.75)
        .with_near_clip(0.3)
        .with_far_clip(750.0)
        .with_sensor_height(18.66)
        .with_aperture(1.4)
        .with_focus_distance(3.5)
        .with_blade_count(9)
        .with_blade_rotation(0.5)
        .with_blade_curvature(0.25);
    world.add_component(
        entity,
        Camera3D {
            lens,
            shutter_time: 1.0 / 125.0,
            iso: 400.0,
            exposure: ExposureSettings {
                mode: Some(ExposureMode::Physical),
                ev100: 12.0,
                compensation: -0.5,
                ..ExposureSettings::default()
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
        table.get("ExposureMode").and_then(acacia_binary::Value::as_str),
        Some("Physical")
    );
    assert_eq!(
        table.get("LensBladeCount").and_then(acacia_binary::Value::as_integer),
        Some(9)
    );
    // The field of view and the blade rotation author in degrees; the clip planes as they are.
    assert_eq!(
        table.get("LensFieldOfView").and_then(acacia_binary::Value::as_float),
        Some(acacia_binary::f32_to_decimal_f64(0.75f32.to_degrees()))
    );
    assert_eq!(
        table.get("LensBladeRotation").and_then(acacia_binary::Value::as_float),
        Some(acacia_binary::f32_to_decimal_f64(0.5f32.to_degrees()))
    );
    assert_eq!(
        table.get("LensBladeCurvature").and_then(acacia_binary::Value::as_float),
        Some(0.25)
    );
    assert_eq!(
        table.get("LensNearClip").and_then(acacia_binary::Value::as_float),
        Some(0.3)
    );
    assert_eq!(
        table.get("LensFarClip").and_then(acacia_binary::Value::as_float),
        Some(750.0)
    );

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();
    let camera = world.get_component::<Camera3D>(loaded).unwrap();
    assert_eq!(camera.lens, lens);
    assert_eq!(camera.shutter_time, 1.0 / 125.0);
    assert_eq!(camera.iso, 400.0);
    assert_eq!(camera.exposure.mode, Some(ExposureMode::Physical));
    assert_eq!(camera.exposure.ev100, 12.0);
    assert_eq!(camera.exposure.compensation, -0.5);
}

/// A camera saved before the lens existed loads with the default lens and
/// shutter and keeps its authored exposure, in the project's default mode,
/// which is Fixed unless the project sets another.
#[test]
fn camera_without_lens_keys_loads_the_default_lens_in_the_project_mode() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera3D").unwrap();

    let mut table = acacia_binary::Table::new();
    table.insert("ExposureEv100".into(), acacia_binary::Value::Float(8.0));
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table)).unwrap();

    let camera = world.get_component::<Camera3D>(entity).unwrap();
    assert_eq!(camera.lens, CameraLens::default());
    assert_eq!(camera.shutter_time, 1.0 / 50.0);
    assert_eq!(camera.iso, 100.0);
    assert_eq!(camera.exposure.mode, None);
    assert_eq!(camera.exposure.ev100, 8.0);
}

/// The lens holds the field of view whatever the projection, so an
/// orthographic camera saves and loads it beside its size.
#[test]
fn an_orthographic_camera_keeps_its_lens_field_of_view() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera3D").unwrap();

    let entity = world.spawn();
    let lens = CameraLens::default().with_field_of_view(1.25);
    world.add_component(
        entity,
        Camera3D {
            projection: Projection {
                projection_type: ProjectionType::Orthographic,
                aspect: 2.0,
                orthographic_size: 2.0,
            },
            lens,
            ..Camera3D::default()
        },
    );
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("Camera3D is present");

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();
    assert_eq!(world.get_component::<Camera3D>(loaded).unwrap().lens, lens);
}

/// A field of view at or below a thousandth of a degree cannot frame a
/// scene, so it loads as the default lens's.
#[test]
fn a_field_of_view_too_narrow_to_keep_loads_the_default() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera3D").unwrap();

    for (degrees, expected) in [
        (0.001, CameraLens::default().field_of_view),
        (0.002, 0.002f32.to_radians()),
    ] {
        let mut table = acacia_binary::Table::new();
        table.insert("LensFieldOfView".into(), acacia_binary::Value::Float(degrees));
        let entity = world.spawn();
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table)).unwrap();
        let lens = world.get_component::<Camera3D>(entity).unwrap().lens;
        assert_eq!(lens.field_of_view, expected, "{degrees} degrees");
    }
}

/// A lens or an exposure no camera takes does not load.
#[test]
fn a_camera_refuses_a_lens_and_an_exposure_out_of_range() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera3D").unwrap();

    for (key, value) in [
        ("LensBladeCount", acacia_binary::Value::Integer(2)),
        ("LensBladeCurvature", acacia_binary::Value::Float(1.5)),
        ("ExposureHighPercent", acacia_binary::Value::Float(101.0)),
    ] {
        let mut table = acacia_binary::Table::new();
        table.insert(key.into(), value);
        let entity = world.spawn();
        let result = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));
        assert!(result.is_err(), "{key}");
        assert!(world.get_component::<Camera3D>(entity).is_none(), "{key}");
    }
}

#[test]
fn camera_exposure_mode_rejects_unknown_value() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert("ExposureMode".into(), acacia_binary::Value::String("Manual".into()));

    let result = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<Camera3D>(entity).is_none());
}

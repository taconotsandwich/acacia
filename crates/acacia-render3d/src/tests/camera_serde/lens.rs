use acacia_render::camera::ExposureMode;

use super::*;
use crate::{CameraEffects, CameraLens, ExposureSettings};

#[test]
fn camera_lens_shutter_and_exposure_mode_round_trip() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    let lens = CameraLens {
        sensor_height: 18.66,
        aperture: 1.4,
        focus_distance: 3.5,
        blade_count: 9,
        blade_rotation: 15.0,
    };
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
        table
            .get("ExposureMode")
            .and_then(acacia_binary::Value::as_str),
        Some("Physical")
    );
    assert_eq!(
        table
            .get("LensBladeCount")
            .and_then(acacia_binary::Value::as_integer),
        Some(9)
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

#[test]
fn camera_exposure_mode_rejects_unknown_value() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert(
        "ExposureMode".into(),
        acacia_binary::Value::String("Manual".into()),
    );

    let result =
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<Camera3D>(entity).is_none());
}

/// A camera's effects author as one switch each, and a camera saved before
/// it had effects loads with none.
#[test]
fn camera_effects_round_trip_and_default_to_none() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera3D").unwrap();

    let entity = world.spawn();
    world.add_component(
        entity,
        Camera3D {
            effects: CameraEffects::ALL,
            ..Camera3D::default()
        },
    );
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("Camera3D is present");
    assert_eq!(
        value
            .as_table()
            .unwrap()
            .get("EffectsDepthOfField")
            .and_then(acacia_binary::Value::as_bool),
        Some(true)
    );
    assert_eq!(
        value
            .as_table()
            .unwrap()
            .get("EffectsMotionBlur")
            .and_then(acacia_binary::Value::as_bool),
        Some(true)
    );
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();
    assert_eq!(
        world.get_component::<Camera3D>(loaded).unwrap().effects,
        CameraEffects::ALL
    );

    let older = world.spawn();
    let table = acacia_binary::Value::Table(acacia_binary::Table::new());
    (descriptor.deserialize_fn)(&mut world, older, &table).unwrap();
    assert_eq!(
        world.get_component::<Camera3D>(older).unwrap().effects,
        CameraEffects::NONE
    );
}

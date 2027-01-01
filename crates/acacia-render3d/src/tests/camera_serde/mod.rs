use super::*;
use crate::camera_lens::CameraLens;
use pins::{DEFAULT_VALUE_PIN, DESCRIPTOR_PIN};

mod pins;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef};
use acacia_ecs::World;
use acacia_node::NodeComponent;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};
use acacia_render::AcaciaRenderer3DId;
use acacia_render::camera::{CameraClearMode, CameraRenderType, CameraViewport};

fn renderer_asset() -> AssetId {
    AssetId::from_stable_name("camera3d-serde-renderer")
}

#[test]
fn camera_descriptor_ids_and_order_are_pinned() {
    assert_eq!(descriptor_id_report(&Camera3D::component_descriptor()), DESCRIPTOR_PIN);
}

#[test]
fn camera_authored_default_is_pinned() {
    assert_eq!(value_report(&Camera3D::default_component_value()), DEFAULT_VALUE_PIN);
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
            projection_type: ProjectionType::Orthographic {
                left: -6.0,
                right: 6.0,
                bottom: -2.0,
                top: 2.0,
            },
            lens: CameraLens {
                near_clip: 0.25,
                far_clip: 250.0,
                ..CameraLens::default()
            },
            ..Camera3D::default()
        },
    );

    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("Camera3D is present");
    let table = value.as_table().unwrap();
    assert_eq!(table.get("Aspect").and_then(acacia_binary::Value::as_float), Some(3.0));
    assert_eq!(
        table.get("OrthographicSize").and_then(acacia_binary::Value::as_float),
        Some(4.0)
    );
    assert_eq!(
        table.get("LensNearClip").and_then(acacia_binary::Value::as_float),
        Some(0.25)
    );
    assert_eq!(
        table.get("LensFarClip").and_then(acacia_binary::Value::as_float),
        Some(250.0)
    );

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();
    let camera = world.get_component::<Camera3D>(loaded).unwrap();
    assert_eq!(
        camera.projection_type,
        ProjectionType::Orthographic {
            left: -6.0,
            right: 6.0,
            bottom: -2.0,
            top: 2.0,
        }
    );
    assert_eq!([camera.lens.near_clip, camera.lens.far_clip], [0.25, 250.0]);
}

#[test]
fn camera_rejects_invalid_priority() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert("Priority".into(), acacia_binary::Value::String("invalid".into()));

    let result = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<Camera3D>(entity).is_none());
}

#[test]
#[cfg(feature = "authoring")]
fn culling_mask_field_uses_render_layer_metadata() {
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
            .any(|attribute| attribute.name == "RenderLayers"),
        "CullingMask must carry the RenderLayers marker so the inspector decodes it \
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
    table.insert("ClearMode".into(), acacia_binary::Value::String("LegacyClear".into()));

    let result = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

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

    let result = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<Camera3D>(entity).is_none());
}

#[test]
fn camera_orthographic_size_falls_back_unless_finite_and_positive() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera3D").unwrap();

    for size in [0.0, -4.0, f64::INFINITY] {
        let mut table = acacia_binary::Table::new();
        table.insert(
            "ProjectionType".into(),
            acacia_binary::Value::String("Orthographic".into()),
        );
        table.insert("OrthographicSize".into(), acacia_binary::Value::Float(size));
        table.insert("Aspect".into(), acacia_binary::Value::Float(2.0));
        let entity = world.spawn();

        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table)).unwrap();

        assert_eq!(
            world.get_component::<Camera3D>(entity).unwrap().projection_type,
            ProjectionType::Orthographic {
                left: -20.0,
                right: 20.0,
                bottom: -10.0,
                top: 10.0,
            },
            "orthographic size {size}"
        );
    }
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
            environment_effects: acacia_render::EnvironmentEffects::SKY | acacia_render::EnvironmentEffects::FOG,
            clear_color: [0.2, 0.3, 0.4, 1.0],
            render_type: CameraRenderType::Overlay,
            viewport: CameraViewport {
                x: 0.25,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            },
            culling_mask: 0b101,
            target_texture: texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(42)),
            renderer: AcaciaRenderer3DId(renderer_asset()),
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
    assert_eq!(
        camera.environment_effects,
        acacia_render::EnvironmentEffects::SKY | acacia_render::EnvironmentEffects::FOG
    );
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
    assert_eq!(
        camera.target_texture,
        TextureRef::nil(),
        "runtime handles are not authored asset ids"
    );
    assert_eq!(camera.renderer.asset(), Some(renderer_asset()));
}

#[test]
fn target_texture_asset_round_trips_and_runtime_handle_saves_empty() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera3D").unwrap();
    let asset_id = AssetId::from_stable_name("camera3d-target-asset");

    let authored = world.spawn();
    world.add_component(
        authored,
        Camera3D::default()
            .with_target_texture(texture_ref_from_parts(TextureRefParts::RenderTexture(asset_id)))
            .unwrap(),
    );
    let saved = (descriptor.serialize_fn.as_ref().unwrap())(&world, authored)
        .unwrap()
        .expect("Camera3D is present");
    assert_eq!(saved["TargetTexture"].as_str(), Some(asset_id.to_string().as_str()));

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &saved).unwrap();
    assert_eq!(
        world.get_component::<Camera3D>(loaded).unwrap().target_texture(),
        texture_ref_from_parts(TextureRefParts::RenderTexture(asset_id))
    );

    let runtime = world.spawn();
    world.add_component(
        runtime,
        Camera3D::default()
            .with_target_texture(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(42)))
            .unwrap(),
    );
    let saved_runtime = (descriptor.serialize_fn.as_ref().unwrap())(&world, runtime)
        .unwrap()
        .expect("Camera3D is present");
    assert_eq!(saved_runtime["TargetTexture"].as_str(), Some(""));
}

/// A camera that names no renderer, by omitting the key or by the empty string
/// the editor's picker writes when the reference is cleared, draws with the
/// project default.
#[test]
fn unnamed_renderer_reads_as_the_project_default() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera3D").unwrap();

    let omitted = world.spawn();
    let empty = acacia_binary::Value::Table(acacia_binary::Table::new());
    (descriptor.deserialize_fn)(&mut world, omitted, &empty).unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert("Renderer".into(), acacia_binary::Value::String(String::new()));
    let cleared = world.spawn();
    (descriptor.deserialize_fn)(&mut world, cleared, &acacia_binary::Value::Table(table)).unwrap();

    for entity in [omitted, cleared] {
        let camera = world.get_component::<Camera3D>(entity).unwrap();
        assert_eq!(camera.renderer.asset(), None);
    }
}

#[test]
fn environment_effects_author_independent_enabled_by_default_toggles() {
    let descriptor = Camera3D::component_descriptor();
    let defaults = Camera3D::default_component_value();
    let table = defaults.as_table().unwrap();
    for effect in ["Sky", "Fog", "Clouds", "Water"] {
        let key = format!("EnvironmentEffects{effect}");
        assert!(descriptor.fields.iter().any(|field| field.name == key), "missing {key}");
        assert_eq!(table.get(&key), Some(&acacia_binary::Value::Boolean(true)));
    }
}

mod lens;
#[cfg(feature = "authoring")]
mod zones;

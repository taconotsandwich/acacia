use super::*;
use acacia_binary::Value;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef, Vector2Int};
use acacia_ecs::World;
use acacia_node::NodeComponent;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};
use acacia_render::AcaciaRenderer2DId;

fn renderer_asset() -> AssetId {
    AssetId::from_stable_name("camera2d-serde-renderer")
}

/// The `DescriptorId` and every `FieldId` of `Camera2D`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the managed
/// side address this component and its fields by them. They are the values the
/// hand-written descriptor produced before the derive replaced it, so any
/// change to the descriptor key, the field names or the field order that would
/// silently re-seed them fails here instead.
const DESCRIPTOR_PIN: &str = "\
key acacia.render2d.Camera2D
id 72b0ca4f-439c-5763-a2e7-dcb40904e3d6
field 0 Zoom
  id 9912a0e0-1235-5ab6-a8a8-65ca268c3cb7
field 1 ClearColorR
  id cf349b61-3e94-56e1-9089-c53e2fcc2556
field 2 ClearColorG
  id d96512a9-316f-5b02-92a4-e1f205b4d228
field 3 ClearColorB
  id 2d657c62-fe30-5f8d-83fb-6c9a3bd5f89d
field 4 ClearColorA
  id 610f7bc1-e1cd-5696-95f8-74fd66701eb0
field 5 ViewportX
  id 92b04b1e-97ed-57ec-a63d-71f2b2124c07
field 6 ViewportY
  id 0c5ccc3f-688b-585f-b5da-20d87c7e852d
field 7 ViewportWidth
  id 61860c05-9146-5342-bcaa-c42e4951af90
field 8 ViewportHeight
  id 722dd5d8-e0f5-51d4-8114-7b17645f2f14
field 9 TargetTexture
  id 1bc9c54b-9eca-5ba9-a5e9-77452778a693
field 10 CullingMask
  id 6c811294-0ffd-555b-b552-354c0336a479
field 11 ZoneLayers
  id 8ef2727c-b868-55a7-9c35-fba3d1bff182
field 12 Priority
  id e2066d47-73e1-5c19-aeb9-aaf9084232a4
field 13 ClearMode
  id afb05c83-d9a5-5a4f-9dbf-919479c76027
field 14 Renderer
  id cb1e6be3-c3fe-5022-ba0e-fe25b940caf8
field 15 ZoneAnchor
  id 1960c512-c89f-55d1-ba47-bfc4b52cd05f
field 16 ScalingMode
  id 7d950625-3afe-5c87-a139-cf017c3c1b11
field 17 ReferenceResolutionWidth
  id d3674660-676b-59de-9560-c4d1ed306dfc
field 18 ReferenceResolutionHeight
  id a6bf95dc-8ed9-57ea-b823-77dd91f587dc
field 19 FramingMode
  id 04fefd71-2559-5ed6-bae1-ba71f5e956c4
field 20 PixelSnapMode
  id 394be2f0-cdd5-5f0b-abf3-bf339f4461a6
field 21 UpscaleFilter
  id 34b98c26-11b2-53ff-a959-e4b4dfa0354a
field 22 SmoothCamera
  id cf19aa92-75bd-5788-a6cc-faee027b64c9
";

/// The authored table a freshly added `Camera2D` starts from.
const DEFAULT_VALUE_PIN: &str = "\
table
  ClearColorA = float 1.0
  ClearColorB = float 0.0
  ClearColorG = float 0.0
  ClearColorR = float 0.0
  ClearMode = string \"SolidColor\"
  CullingMask = int 4294967295
  FramingMode = string \"Letterbox\"
  Priority = int 0
  ReferenceResolutionHeight = int 180
  ReferenceResolutionWidth = int 320
  Renderer = string \"00000000-0000-0000-0000-000000000000\"
  ScalingMode = string \"Free\"
  SmoothCamera = bool false
  TargetTexture = string \"\"
  ViewportHeight = float 1.0
  ViewportWidth = float 1.0
  ViewportX = float 0.0
  ViewportY = float 0.0
  ZoneAnchor = string \"\"
  ZoneLayers = int 4294967295
  Zoom = float 1.0
";

#[test]
fn camera_descriptor_ids_are_unchanged() {
    assert_eq!(descriptor_id_report(&Camera2D::component_descriptor()), DESCRIPTOR_PIN);
}

#[test]
fn camera_authored_default_is_unchanged() {
    assert_eq!(value_report(&Camera2D::default_component_value()), DEFAULT_VALUE_PIN);
}

#[test]
#[cfg(feature = "authoring")]
fn culling_mask_field_uses_render_layer_metadata() {
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);

    let descriptor = registry.get_by_name("Camera2D").unwrap();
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
fn descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        Camera2D {
            zoom: 2.0,
            clear_color: acacia_core::Color::new(0.1, 0.2, 0.3, 1.0),
            viewport: [0.25, 0.0, 0.5, 1.0],
            target_texture: texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(9)),
            culling_mask: 0xff,
            zone_layers: 0b1010,
            priority: 7,
            clear_mode: 3,
            renderer: AcaciaRenderer2DId(renderer_asset()),
            zone_anchor: None,
            scaling_mode: scaling_mode_to_raw(PixelScalingMode::PixelPerfectViewport),
            reference_resolution: [640, 360],
            framing_mode: framing_mode_to_raw(PixelFramingMode::Expand),
            pixel_snap_mode: pixel_snap_mode_to_raw(Some(PixelSnapMode::Vertex)),
            upscale_filter: upscale_filter_to_raw(Some(PixelUpscaleFilter::SharpBilinear)),
            smooth_camera: true,
        },
    );

    let descriptor = registry.get_by_name("Camera2D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("Camera2D is present");
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let camera = world.get_component::<Camera2D>(loaded).unwrap();
    assert_eq!(camera.zoom, 2.0);
    assert_eq!(camera.clear_color, acacia_core::Color::new(0.1, 0.2, 0.3, 1.0));
    assert_eq!(camera.viewport, [0.25, 0.0, 0.5, 1.0]);
    assert_eq!(
        camera.target_texture,
        TextureRef::nil(),
        "runtime handles are not authored asset ids"
    );
    assert_eq!(camera.culling_mask, 0xff);
    assert_eq!(camera.zone_layers, 0b1010);
    assert_eq!(camera.priority, 7);
    assert_eq!(camera.clear_mode, 3);
    assert_eq!(camera.renderer.asset(), Some(renderer_asset()));
    assert_eq!(camera.scaling_mode(), PixelScalingMode::PixelPerfectViewport);
    assert_eq!(camera.reference_resolution(), Vector2Int::new(640, 360));
    assert_eq!(camera.framing_mode(), PixelFramingMode::Expand);
    assert_eq!(camera.pixel_snap_mode(), Some(PixelSnapMode::Vertex));
    assert_eq!(camera.upscale_filter(), Some(PixelUpscaleFilter::SharpBilinear));
    assert!(camera.smooth_camera());
}

/// A camera that names no renderer, by omitting the key or by the empty string
/// the editor's picker writes when the reference is cleared, draws with the
/// project default.
#[test]
fn unnamed_renderer_reads_as_the_project_default() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera2D").unwrap();

    let omitted = world.spawn();
    (descriptor.deserialize_fn)(&mut world, omitted, &Value::Table(Table::new())).unwrap();
    let mut table = Table::new();
    table.insert("Renderer".into(), Value::String(String::new()));
    let cleared = world.spawn();
    (descriptor.deserialize_fn)(&mut world, cleared, &Value::Table(table)).unwrap();

    for entity in [omitted, cleared] {
        let camera = world.get_component::<Camera2D>(entity).unwrap();
        assert_eq!(camera.renderer.asset(), None);
    }
}

/// The 2D camera's clear mode is the one authored value that does not reject a
/// bad key: a name this build does not know reads as `SolidColor` rather than
/// failing the component, which is what the hand-written decoder did.
#[test]
fn unknown_clear_mode_reads_as_solid_color() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera2D").unwrap();
    let mut table = Table::new();
    table.insert("ClearMode".into(), Value::String("Kaleidoscope".into()));

    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table)).unwrap();

    let camera = world.get_component::<Camera2D>(entity).unwrap();
    assert_eq!(camera.clear_mode, clear_mode_to_raw(CameraClearMode::SolidColor));
}

/// A table carrying none of the group's keys decodes to the whole target and to
/// opaque black, not to the channel type's own zero.
#[test]
fn absent_group_keys_decode_to_their_own_defaults() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera2D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let camera = world.get_component::<Camera2D>(entity).unwrap();
    assert_eq!(camera.clear_color, acacia_core::Color::BLACK);
    assert_eq!(camera.viewport, [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(camera.zoom, 1.0);
    assert_eq!(camera.culling_mask, u32::MAX);
    assert_eq!(camera.scaling_mode(), PixelScalingMode::Free);
    assert_eq!(camera.reference_resolution(), Vector2Int::new(320, 180));
    assert_eq!(camera.framing_mode(), PixelFramingMode::Letterbox);
    assert_eq!(camera.pixel_snap_mode(), None);
    assert_eq!(camera.upscale_filter(), None);
    assert!(!camera.smooth_camera());
}

#[test]
fn pixel_perfect_overrides_omit_unset_keep_explicit_none_and_reject_empty_string() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera2D").unwrap();

    // Default camera omits both optional override keys when serialized.
    let unset = world.spawn();
    world.add_component(unset, Camera2D::default());
    let saved_unset = (descriptor.serialize_fn.as_ref().unwrap())(&world, unset)
        .unwrap()
        .expect("Camera2D is present");
    assert!(saved_unset.as_table().unwrap().get("PixelSnapMode").is_none());
    assert!(saved_unset.as_table().unwrap().get("UpscaleFilter").is_none());

    // Explicit "None" and "Nearest" round-trip as explicit Some(...) overrides, not unset.
    let explicit = world.spawn();
    world.add_component(
        explicit,
        Camera2D::default()
            .with_pixel_snap_mode(Some(PixelSnapMode::None))
            .with_upscale_filter(Some(PixelUpscaleFilter::Nearest)),
    );
    let saved_explicit = (descriptor.serialize_fn.as_ref().unwrap())(&world, explicit)
        .unwrap()
        .expect("Camera2D is present");
    assert_eq!(saved_explicit["PixelSnapMode"].as_str(), Some("None"));
    assert_eq!(saved_explicit["UpscaleFilter"].as_str(), Some("Nearest"));

    let reloaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, reloaded, &saved_explicit).unwrap();
    let cam = *world.get_component::<Camera2D>(reloaded).unwrap();
    assert_eq!(cam.pixel_snap_mode(), Some(PixelSnapMode::None));
    assert_eq!(cam.upscale_filter(), Some(PixelUpscaleFilter::Nearest));

    // Empty string is rejected for both keys; unset must be an omitted key.
    for key in ["PixelSnapMode", "UpscaleFilter"] {
        let entity = world.spawn();
        let mut table = Table::new();
        table.insert(key.into(), Value::String(String::new()));
        assert!(
            (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table)).is_err(),
            "{key} must reject empty string"
        );
    }
}

#[test]
fn camera_rejects_invalid_pixel_settings() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera2D").unwrap();

    for (key, value) in [
        ("ScalingMode", Value::String("Unknown".into())),
        ("FramingMode", Value::String("Unknown".into())),
        ("PixelSnapMode", Value::String("Unknown".into())),
        ("UpscaleFilter", Value::String("Unknown".into())),
        ("SmoothCamera", Value::String("Unknown".into())),
        ("ReferenceResolutionWidth", Value::Integer(0)),
        ("ReferenceResolutionHeight", Value::Integer(0)),
    ] {
        let entity = world.spawn();
        let mut table = Table::new();
        table.insert(key.into(), value);
        assert!(
            (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table)).is_err(),
            "{key} should fail deserialization"
        );
    }
}

#[test]
fn camera_rejects_invalid_zoom() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera2D").unwrap();
    let mut table = Table::new();
    table.insert("Zoom".into(), Value::String("invalid".into()));

    let result = (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<Camera2D>(entity).is_none());
}

#[test]
fn target_texture_asset_round_trips_and_runtime_handle_saves_empty() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera2D").unwrap();
    let asset_id = AssetId::from_stable_name("camera2d-target-asset");

    let authored = world.spawn();
    world.add_component(
        authored,
        Camera2D::default()
            .with_target_texture(texture_ref_from_parts(TextureRefParts::RenderTexture(asset_id)))
            .unwrap(),
    );
    let saved = (descriptor.serialize_fn.as_ref().unwrap())(&world, authored)
        .unwrap()
        .expect("Camera2D is present");
    assert_eq!(saved["TargetTexture"].as_str(), Some(asset_id.to_string().as_str()));

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &saved).unwrap();
    assert_eq!(
        world.get_component::<Camera2D>(loaded).unwrap().target_texture(),
        texture_ref_from_parts(TextureRefParts::RenderTexture(asset_id))
    );

    let runtime = world.spawn();
    world.add_component(
        runtime,
        Camera2D::default()
            .with_target_texture(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(42)))
            .unwrap(),
    );
    let saved_runtime = (descriptor.serialize_fn.as_ref().unwrap())(&world, runtime)
        .unwrap()
        .expect("Camera2D is present");
    assert_eq!(saved_runtime["TargetTexture"].as_str(), Some(""));
}

#[cfg(feature = "authoring")]
mod zones;

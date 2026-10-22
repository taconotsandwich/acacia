use super::*;
use acacia_binary::Value;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::NodeComponent;
use acacia_render::Renderer2DId;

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
component Camera2D
key acacia.render2d.Camera2D
id 72b0ca4f-439c-5763-a2e7-dcb40904e3d6
display Camera2D
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires2D
required 0
layout_hash None
field 0 Zoom
  id 9912a0e0-1235-5ab6-a8a8-65ca268c3cb7
  type F32
  display Zoom
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 BackgroundR
  id 90fca89a-be72-55c3-affd-cb40703f84d7
  type F32
  display Background R
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 2 BackgroundG
  id e75c67e6-7a4d-5f2b-9cbd-690068ce882d
  type F32
  display Background G
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 3 BackgroundB
  id c4d21b13-30f5-531a-93da-28b89d340877
  type F32
  display Background B
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 4 BackgroundA
  id e2828141-d3f2-5acb-bcb8-8237789e3d93
  type F32
  display Background A
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 5 ViewportX
  id 92b04b1e-97ed-57ec-a63d-71f2b2124c07
  type F32
  display Viewport X
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 6 ViewportY
  id 0c5ccc3f-688b-585f-b5da-20d87c7e852d
  type F32
  display Viewport Y
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 7 ViewportWidth
  id 61860c05-9146-5342-bcaa-c42e4951af90
  type F32
  display Viewport Width
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 8 ViewportHeight
  id 722dd5d8-e0f5-51d4-8114-7b17645f2f14
  type F32
  display Viewport Height
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 9 TargetTexture
  id 1bc9c54b-9eca-5ba9-a5e9-77452778a693
  type AssetRef { asset_type: Some(DescriptorRef { id: DescriptorId(20d105a3), key: DescriptorKey(\"RenderTextureAsset\") }) }
  display Target Texture
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 10 CullingMask
  id 6c811294-0ffd-555b-b552-354c0336a479
  type U32
  display Culling Mask
  default None
  attributes [FieldAttribute { name: \"RenderLayers\", arguments: Null }]
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 11 ZoneLayers
  id 8ef2727c-b868-55a7-9c35-fba3d1bff182
  type U32
  display Zone Layers
  default None
  attributes [FieldAttribute { name: \"ZoneLayers\", arguments: Null }]
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 12 Priority
  id e2066d47-73e1-5c19-aeb9-aaf9084232a4
  type I32
  display Priority
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 13 ClearMode
  id afb05c83-d9a5-5a4f-9dbf-919479c76027
  type Enum { variants: [\"Skybox\", \"SolidColor\", \"DepthOnly\", \"DontClear\"] }
  display Clear Mode
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 14 Renderer
  id cb1e6be3-c3fe-5022-ba0e-fe25b940caf8
  type AssetRef { asset_type: Some(DescriptorRef { id: DescriptorId(38008e5d), key: DescriptorKey(\"AcaciaRendererAsset2D\") }) }
  display Renderer
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The authored table a freshly added `Camera2D` starts from.
const DEFAULT_VALUE_PIN: &str = "\
table
  BackgroundA = float 1.0
  BackgroundB = float 0.0
  BackgroundG = float 0.0
  BackgroundR = float 0.0
  ClearMode = string \"SolidColor\"
  CullingMask = int 4294967295
  Priority = int 0
  Renderer = string \"00000000-0000-0000-0000-000000000000\"
  TargetTexture = string \"\"
  ViewportHeight = float 1.0
  ViewportWidth = float 1.0
  ViewportX = float 0.0
  ViewportY = float 0.0
  ZoneLayers = int 4294967295
  Zoom = float 1.0
";

#[test]
fn camera_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&Camera2D::component_descriptor()),
        DESCRIPTOR_PIN
    );
}

#[test]
fn camera_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&Camera2D::default_component_value()),
        DEFAULT_VALUE_PIN
    );
}

#[test]
#[cfg(feature = "authoring")]
fn culling_mask_field_uses_render_layer_metadata() {
    let mut registry = NodeComponentRegistry::new();
    register_camera2d_descriptor(&mut registry);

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
    register_camera2d_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        Camera2D {
            zoom: 2.0,
            background_color: [0.1, 0.2, 0.3, 1.0],
            viewport: [0.25, 0.0, 0.5, 1.0],
            target_texture: 9,
            culling_mask: 0xff,
            zone_layers: 0b1010,
            priority: 7,
            clear_mode: 3,
            renderer: Renderer2DId(renderer_asset()),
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
    assert_eq!(camera.background_color, [0.1, 0.2, 0.3, 1.0]);
    assert_eq!(camera.viewport, [0.25, 0.0, 0.5, 1.0]);
    assert_eq!(
        camera.target_texture, 0,
        "runtime handles are not authored asset ids"
    );
    assert_eq!(camera.culling_mask, 0xff);
    assert_eq!(camera.zone_layers, 0b1010);
    assert_eq!(camera.priority, 7);
    assert_eq!(camera.clear_mode, 3);
    assert_eq!(camera.renderer.asset(), Some(renderer_asset()));
}

/// A camera that names no renderer, by omitting the key or by the empty string
/// the editor's picker writes when the reference is cleared, draws with the
/// project default.
#[test]
fn unnamed_renderer_reads_as_the_project_default() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera2d_descriptor(&mut registry);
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
    register_camera2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera2D").unwrap();
    let mut table = Table::new();
    table.insert("ClearMode".into(), Value::String("Kaleidoscope".into()));

    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table)).unwrap();

    let camera = world.get_component::<Camera2D>(entity).unwrap();
    assert_eq!(
        camera.clear_mode,
        clear_mode_to_raw(CameraClearMode::SolidColor)
    );
}

/// A table carrying none of the group's keys decodes to the whole target and to
/// opaque black, not to the channel type's own zero.
#[test]
fn absent_group_keys_decode_to_their_own_defaults() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera2D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let camera = world.get_component::<Camera2D>(entity).unwrap();
    assert_eq!(camera.background_color, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(camera.viewport, [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(camera.zoom, 1.0);
    assert_eq!(camera.culling_mask, u32::MAX);
}

#[test]
fn camera_rejects_invalid_zoom() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera2d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Camera2D").unwrap();
    let mut table = Table::new();
    table.insert("Zoom".into(), Value::String("invalid".into()));

    let result = (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<Camera2D>(entity).is_none());
}

#[cfg(feature = "authoring")]
mod zones;

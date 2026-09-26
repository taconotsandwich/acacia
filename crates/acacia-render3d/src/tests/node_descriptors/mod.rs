use super::*;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::NodeComponent;

use crate::decal::DecalChannels;

/// The `DescriptorId` and every `FieldId` of `Decal`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the
/// managed side address this component and its fields by them. They are the
/// values the hand-written descriptor produced before the derive replaced
/// it, so any change to the descriptor key, the field names or the field
/// order that would silently re-seed them fails here instead.
const DECAL_DESCRIPTOR_PIN: &str = "\
component Decal
key acacia.render3d.Decal
id bfa048f8-88c1-5129-9220-264c3ca27bdf
display Decal
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires3D
required 0
layout_hash None
field 0 material
  id 5e6d8d05-d594-5411-8da0-c04a348b509b
  type AssetRef { asset_type: None }
  display Material
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 enabled
  id 6cb39c95-0f0e-5df2-b68d-98c57f838831
  type Bool
  display Enabled
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 2 priority
  id 74001435-df01-5ae2-af9e-4b66dfff1e11
  type I32
  display Priority
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 3 layer_mask
  id 3aeccf2d-923d-5f58-9123-c2313bdfd88b
  type U32
  display Layer Mask
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 4 channels
  id b5f96965-f1bc-51c8-b8c4-eb270bc47853
  type U32
  display Channels
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The authored table a freshly added `Decal` starts from: enabled, on
/// every layer, writing every GBuffer channel, with no material yet.
const DECAL_DEFAULT_VALUE_PIN: &str = "\
table
  channels = int 7
  enabled = bool true
  layer_mask = int 4294967295
  material = string \"00000000-0000-0000-0000-000000000000\"
  priority = int 0
";

/// `SkinnedMeshRenderer3D` authors as a bare marker, so its descriptor
/// carries an id and no fields at all.
const SKINNED_MESH_RENDERER_DESCRIPTOR_PIN: &str = "\
component SkinnedMeshRenderer3D
key acacia.render3d.SkinnedMeshRenderer3D
id 01a2265f-8001-5f3f-bf72-051dcd468a08
display SkinnedMeshRenderer3D
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires3D
required 0
layout_hash None
";

const SKINNED_MESH_RENDERER_DEFAULT_VALUE_PIN: &str = "\
table
";

#[test]
fn decal_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&Decal::component_descriptor()),
        DECAL_DESCRIPTOR_PIN
    );
}

#[test]
fn decal_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&Decal::default_component_value()),
        DECAL_DEFAULT_VALUE_PIN
    );
}

#[test]
fn skinned_mesh_renderer_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&SkinnedMeshRenderer3D::component_descriptor()),
        SKINNED_MESH_RENDERER_DESCRIPTOR_PIN
    );
}

#[test]
fn skinned_mesh_renderer_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&SkinnedMeshRenderer3D::default_component_value()),
        SKINNED_MESH_RENDERER_DEFAULT_VALUE_PIN
    );
}

#[test]
fn skinned_mesh_renderer_descriptor_round_trips_as_a_marker() {
    let mut world = World::new();
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    let mut registry = NodeComponentRegistry::new();
    register_skinned_mesh_renderer_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("SkinnedMeshRenderer3D").unwrap();
    (descriptor.deserialize_fn)(
        &mut world,
        entity,
        &acacia_binary::Value::Table(acacia_binary::Table::new()),
    )
    .unwrap();

    let renderer = world
        .get_component::<SkinnedMeshRenderer3D>(entity)
        .expect("the marker decodes into a runtime component");
    assert!(renderer.skin_matrices().is_empty());
    assert!(renderer.influences().is_empty());

    let serialized = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("SkinnedMeshRenderer3D is present");
    assert!(serialized.as_table().unwrap().is_empty());
}

#[test]
fn decal_descriptor_round_trips_runtime_component() {
    let mut world = World::new();
    world.register_component::<Decal>("Decal");
    let mut registry = NodeComponentRegistry::new();
    register_decal_descriptor(&mut registry);

    let material = AssetId::new();
    let entity = world.spawn();
    let descriptor = registry.get_by_name("Decal").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert(
        "material".into(),
        acacia_binary::Value::String(material.to_string()),
    );
    table.insert("priority".into(), acacia_binary::Value::Integer(3));
    table.insert("layer_mask".into(), acacia_binary::Value::Integer(0b101));
    table.insert("channels".into(), acacia_binary::Value::Integer(0b011));

    (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table)).unwrap();

    let decal = world.get_component::<Decal>(entity).unwrap();
    assert_eq!(decal.material, material);
    assert_eq!(decal.priority, 3);
    assert_eq!(decal.layer_mask, 0b101);
    assert_eq!(
        decal.channels,
        DecalChannels::ALBEDO | DecalChannels::NORMAL
    );

    let serialized = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("Decal is present");
    let serialized = serialized.as_table().unwrap();
    let material_text = material.to_string();
    assert_eq!(
        serialized
            .get("material")
            .and_then(acacia_binary::Value::as_str),
        Some(material_text.as_str())
    );
    assert_eq!(
        serialized
            .get("channels")
            .and_then(acacia_binary::Value::as_integer),
        Some(0b011)
    );
}

#[test]
fn decal_channels_reject_bits_beyond_a_byte() {
    let mut world = World::new();
    world.register_component::<Decal>("Decal");
    let mut registry = NodeComponentRegistry::new();
    register_decal_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("Decal").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert("channels".into(), acacia_binary::Value::Integer(256));

    let error =
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
            .unwrap_err();

    assert_eq!(
        error.to_string(),
        "component deserialization error: Decal: field 'channels' must be between 0 and 255"
    );
    assert!(world.get_component::<Decal>(entity).is_none());
}

/// A freshly added `BillboardRenderer` starts with no material, so the
/// authored default is the same on every call.
#[test]
fn billboard_renderer_authored_default_has_no_material() {
    let mut registry = NodeComponentRegistry::new();
    register_billboard_renderer_descriptor(&mut registry);
    let default_fn = registry
        .get_by_name("BillboardRenderer")
        .unwrap()
        .default_fn
        .clone()
        .expect("BillboardRenderer has an authored default");

    let first = default_fn().unwrap();
    let nil = AssetId::NIL.to_string();

    assert_eq!(
        first
            .as_table()
            .unwrap()
            .get("material")
            .and_then(acacia_binary::Value::as_str),
        Some(nil.as_str())
    );
    assert_eq!(first, default_fn().unwrap());
}

#[test]
fn decal_descriptor_uses_render_descriptor_key() {
    let mut registry = NodeComponentRegistry::new();
    register_decal_descriptor(&mut registry);

    let key = desc::DescriptorKey::new("acacia.render3d.Decal").unwrap();
    assert!(registry.get_by_descriptor_key(&key).is_some());
}

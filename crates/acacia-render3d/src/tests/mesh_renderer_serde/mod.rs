use super::*;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::NodeComponent;

use crate::components::MaterialId;

/// The `DescriptorId` and every `FieldId` of `MeshRenderer3D`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the
/// managed side address this component and its fields by them. They are the
/// values the hand-written descriptor produced before the derive replaced
/// it, so any change to the descriptor key, the field names or the field
/// order that would silently re-seed them fails here instead.
const DESCRIPTOR_PIN: &str = "\
component MeshRenderer3D
key acacia.render3d.MeshRenderer3D
id 1c7ed362-4649-5048-b456-09cea11f8614
display MeshRenderer3D
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires3D
required 0
layout_hash None
field 0 Material
  id 7a4f3bbe-c82a-50ea-a4ee-0f927cba8cc7
  type AssetRef { asset_type: None }
  display Material
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 SortLayer
  id e3658675-0045-5c02-9a6f-459111b3294e
  type U32
  display Sort Layer
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 2 SortOrder
  id c2891cb3-569e-5638-b52a-b20e75eb686d
  type U32
  display Sort Order
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 3 CastsShadows
  id 128e3298-51e0-5f99-98f0-4f27677b70ea
  type Bool
  display Casts Shadows
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 4 GlobalIllumination
  id 096f4765-dbd8-53be-add5-a32a5f934942
  type Enum { variants: [\"ProbeVolumes\", \"Lightmap\"] }
  display Global Illumination
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 5 LightmapScale
  id a9844c60-d294-5039-82f9-1a5df4b75d62
  type F32
  display Lightmap Scale
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The authored table a freshly added `MeshRenderer3D` starts from. It is
/// not `MeshRenderer3D::default()`: the runtime default mints a fresh material
/// id, while the authored default is the nil reference.
const DEFAULT_VALUE_PIN: &str = "\
table
  CastsShadows = bool true
  GlobalIllumination = string \"ProbeVolumes\"
  LightmapScale = float 1.0
  Material = string \"00000000-0000-0000-0000-000000000000\"
  SortLayer = int 0
  SortOrder = int 0
";

#[test]
fn mesh_renderer_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&MeshRenderer3D::component_descriptor()),
        DESCRIPTOR_PIN
    );
}

#[test]
fn mesh_renderer_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&MeshRenderer3D::default_component_value()),
        DEFAULT_VALUE_PIN
    );
}

#[test]
fn mesh_renderer_descriptor_round_trips_runtime_component() {
    let mut world = World::new();
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    let mut registry = NodeComponentRegistry::new();
    register_mesh_renderer_descriptor(&mut registry);

    let material = AssetId::new();
    let entity = world.spawn();
    world.add_component(
        entity,
        MeshRenderer3D {
            material: MaterialId(material),
            sort_layer: 3,
            sort_order: 42,
            casts_shadows: false,
            global_illumination: crate::GlobalIllumination::ProbeVolumes,
            lightmap_scale: 1.0,
        },
    );

    let descriptor = registry.get_by_name("MeshRenderer3D").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("MeshRenderer3D is present");

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let renderer = world.get_component::<MeshRenderer3D>(loaded).unwrap();
    assert_eq!(renderer.material.0, material);
    assert_eq!(renderer.sort_layer, 3);
    assert_eq!(renderer.sort_order, 42);
    assert!(!renderer.casts_shadows);
}

#[test]
fn mesh_renderer_shadow_flag_rejects_integer() {
    let mut world = World::new();
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    let mut registry = NodeComponentRegistry::new();
    register_mesh_renderer_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("MeshRenderer3D").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert("CastsShadows".into(), acacia_binary::Value::Integer(1));

    let result =
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<MeshRenderer3D>(entity).is_none());
}

#[test]
fn renderer_authored_gi_selection_survives_loading_and_saving() {
    let mut world = World::new();
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    let mut registry = NodeComponentRegistry::new();
    register_mesh_renderer_descriptor(&mut registry);
    let descriptor = registry.get_by_name("MeshRenderer3D").unwrap();
    let acacia_binary::Value::Table(mut table) = MeshRenderer3D::default_component_value() else {
        panic!("component table");
    };
    table.insert(
        "GlobalIllumination".into(),
        acacia_binary::Value::String("Lightmap".into()),
    );
    table.insert("LightmapScale".into(), acacia_binary::Value::Float(2.5));
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table)).unwrap();
    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    let acacia_binary::Value::Table(encoded) = encoded else {
        panic!("component table");
    };
    assert_eq!(
        encoded.get("GlobalIllumination"),
        Some(&acacia_binary::Value::String("Lightmap".into()))
    );
    assert_eq!(
        encoded.get("LightmapScale"),
        Some(&acacia_binary::Value::Float(2.5))
    );
}

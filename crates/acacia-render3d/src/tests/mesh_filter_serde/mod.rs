use super::*;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::NodeComponent;

/// The `DescriptorId` and the `FieldId` of `MeshFilter3D`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the
/// managed side address this component and its field by them. They are the
/// values the hand-written descriptor produced before the derive replaced
/// it, so any change to the descriptor key or the field name that would
/// silently re-seed them fails here instead.
const DESCRIPTOR_PIN: &str = "\
component MeshFilter3D
key acacia.render3d.MeshFilter3D
id 6d14b33c-d955-5601-9737-cac8a1909b39
display MeshFilter3D
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires3D
required 0
layout_hash None
field 0 Mesh
  id 682de11f-eac5-5bb6-b724-0c83990d74de
  type AssetRef { asset_type: Some(DescriptorRef { id: DescriptorId(4cac5560), key: DescriptorKey(\"acacia.mesh.mesh\") }) }
  display Mesh
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The authored table a freshly added `MeshFilter3D` starts from. Only the
/// mesh reference is authored; the LOD alternatives are derived state.
const DEFAULT_VALUE_PIN: &str = "\
table
  Mesh = string \"00000000-0000-0000-0000-000000000000\"
";

#[test]
fn mesh_filter_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&MeshFilter3D::component_descriptor()),
        DESCRIPTOR_PIN
    );
}

#[test]
fn mesh_filter_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&MeshFilter3D::default_component_value()),
        DEFAULT_VALUE_PIN
    );
}

#[test]
fn mesh_filter_descriptor_writes_runtime_component() {
    let mut world = World::new();
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    let mut registry = NodeComponentRegistry::new();
    register_mesh_filter_descriptor(&mut registry);

    let mesh = AssetId::new();
    let entity = world.spawn();
    let descriptor = registry.get_by_name("MeshFilter3D").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert(
        "Mesh".into(),
        acacia_binary::Value::String(mesh.to_string()),
    );

    (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table)).unwrap();

    let filter = world.get_component::<MeshFilter3D>(entity).unwrap();
    assert_eq!(filter.mesh.id(), mesh);
    assert!(filter.lod_meshes.is_empty());
}

#[test]
fn mesh_filter_descriptor_rejects_non_asset_id_mesh() {
    let mut world = World::new();
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    let mut registry = NodeComponentRegistry::new();
    register_mesh_filter_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("MeshFilter3D").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert("Mesh".into(), acacia_binary::Value::Integer(1));

    let error =
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
            .unwrap_err();

    assert_eq!(
        error.to_string(),
        "component deserialization error: MeshFilter3D: field 'Mesh' must be an asset id string"
    );
    assert!(world.get_component::<MeshFilter3D>(entity).is_none());
}

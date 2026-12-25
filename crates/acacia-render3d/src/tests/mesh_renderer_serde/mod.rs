use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::NodeComponent;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};

use crate::components::MaterialId;

/// The `DescriptorId` and every `FieldId` of `MeshRenderer`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the
/// managed side address this component and its fields by them. They are the
/// values the hand-written descriptor produced before the derive replaced
/// it, so any change to the descriptor key, the field names or the field
/// order that would silently re-seed them fails here instead.
const DESCRIPTOR_PIN: &str = "\
key acacia.render3d.MeshRenderer
id a82d1c2b-385c-5f86-9e06-fbc574fb66a1
field 0 Material
  id a886e942-73fc-55cc-a807-757b497c4ef1
field 1 SortLayer
  id 6e18645c-1945-5ed0-a432-3a4bb6890b13
field 2 SortOrder
  id 34f9fa0c-7f07-5fc1-9910-ccffafae6556
field 3 CastsShadows
  id fb834ea7-7fee-5ef0-8f97-308ec8e4b85a
field 4 GlobalIllumination
  id cf31df4e-a2b6-58a0-b549-fcfbd29bd5d3
field 5 LightmapScale
  id d2445fe9-006e-554b-9681-99acf4e9411e
";

/// The authored table a freshly added `MeshRenderer` starts from. It is
/// not `MeshRenderer::default()`: the runtime default mints a fresh material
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
        descriptor_id_report(&MeshRenderer::component_descriptor()),
        DESCRIPTOR_PIN
    );
}

#[test]
fn mesh_renderer_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&MeshRenderer::default_component_value()),
        DEFAULT_VALUE_PIN
    );
}

#[test]
fn mesh_renderer_descriptor_round_trips_runtime_component() {
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_mesh_renderer_descriptor(&mut registry);

    let material = AssetId::new();
    let entity = world.spawn();
    world.add_component(
        entity,
        MeshRenderer {
            material: MaterialId(material),
            sort_layer: SortLayer::new(3),
            sort_order: SortOrder::new(42),
            casts_shadows: false,
            global_illumination: crate::GlobalIllumination::ProbeVolumes,
            lightmap_scale: 1.0,
        },
    );

    let descriptor = registry.get_by_name("MeshRenderer").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .expect("MeshRenderer is present");

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let renderer = world.get_component::<MeshRenderer>(loaded).unwrap();
    assert_eq!(renderer.material.0, material);
    assert_eq!(renderer.sort_layer, SortLayer::new(3));
    assert_eq!(renderer.sort_order, SortOrder::new(42));
    assert!(!renderer.casts_shadows);
}

#[test]
fn mesh_renderer_shadow_flag_rejects_integer() {
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_mesh_renderer_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("MeshRenderer").unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert("CastsShadows".into(), acacia_binary::Value::Integer(1));

    let result = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

    assert!(result.is_err());
    assert!(world.get_component::<MeshRenderer>(entity).is_none());
}

#[test]
fn renderer_authored_gi_selection_survives_loading_and_saving() {
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_mesh_renderer_descriptor(&mut registry);
    let descriptor = registry.get_by_name("MeshRenderer").unwrap();
    let acacia_binary::Value::Table(mut table) = MeshRenderer::default_component_value() else {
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
    assert_eq!(encoded.get("LightmapScale"), Some(&acacia_binary::Value::Float(2.5)));
}

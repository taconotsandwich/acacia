use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::NodeComponent;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};

use crate::components::MaterialId;
use acacia_core::ShadowCastingMode;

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
field 3 ShadowCastingMode
  id e5bb793a-4594-5cdd-b0cd-5dfaf162d126
field 4 ReceiveShadows
  id 2efc97e0-b74f-5590-84a9-66a4f51cdda4
field 5 GlobalIllumination
  id cf31df4e-a2b6-58a0-b549-fcfbd29bd5d3
field 6 LightmapScale
  id d2445fe9-006e-554b-9681-99acf4e9411e
";

/// The authored table a freshly added `MeshRenderer` starts from. It is
/// not `MeshRenderer::default()`: the runtime default mints a fresh material
/// id, while the authored default is the nil reference.
const DEFAULT_VALUE_PIN: &str = "\
table
  GlobalIllumination = string \"ProbeVolumes\"
  LightmapScale = float 1.0
  Material = string \"00000000-0000-0000-0000-000000000000\"
  ReceiveShadows = bool true
  ShadowCastingMode = string \"On\"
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
            shadow_casting_mode: ShadowCastingMode::TwoSided,
            receive_shadows: false,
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
    assert_eq!(renderer.shadow_casting_mode, ShadowCastingMode::TwoSided);
    assert!(!renderer.receive_shadows);
}

#[test]
fn mesh_renderer_shadow_fields_reject_legacy_and_invalid_values() {
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_mesh_renderer_descriptor(&mut registry);

    let descriptor = registry.get_by_name("MeshRenderer").unwrap();

    let legacy_entity = world.spawn();
    let mut legacy_table = acacia_binary::Table::new();
    legacy_table.insert("CastsShadows".into(), acacia_binary::Value::Boolean(false));
    let err = (descriptor.deserialize_fn)(&mut world, legacy_entity, &acacia_binary::Value::Table(legacy_table))
        .expect_err("legacy CastsShadows must be rejected");
    let msg = err.to_string();
    assert!(msg.contains("CastsShadows"), "error should name CastsShadows: {msg}");
    assert!(
        msg.contains("ShadowCastingMode"),
        "error should suggest ShadowCastingMode: {msg}"
    );
    assert!(world.get_component::<MeshRenderer>(legacy_entity).is_none());

    let bad_mode_entity = world.spawn();
    let mut bad_mode_table = acacia_binary::Table::new();
    bad_mode_table.insert(
        "ShadowCastingMode".into(),
        acacia_binary::Value::String("Always".into()),
    );
    assert!(
        (descriptor.deserialize_fn)(
            &mut world,
            bad_mode_entity,
            &acacia_binary::Value::Table(bad_mode_table)
        )
        .is_err()
    );
    assert!(world.get_component::<MeshRenderer>(bad_mode_entity).is_none());

    let bad_receive_entity = world.spawn();
    let mut bad_receive_table = acacia_binary::Table::new();
    bad_receive_table.insert("ReceiveShadows".into(), acacia_binary::Value::Integer(1));
    assert!(
        (descriptor.deserialize_fn)(
            &mut world,
            bad_receive_entity,
            &acacia_binary::Value::Table(bad_receive_table)
        )
        .is_err()
    );
    assert!(world.get_component::<MeshRenderer>(bad_receive_entity).is_none());
}

#[test]
fn authored_node_file_with_legacy_casts_shadows_fails_clearly() {
    let mut registry = NodeComponentRegistry::new();
    register_mesh_renderer_descriptor(&mut registry);
    crate::instanced_mesh::register_instanced_mesh_renderer_descriptor(&mut registry);

    for component in ["MeshRenderer", "InstancedMeshRenderer"] {
        let mut world = World::new();
        world.register_component::<MeshRenderer>("MeshRenderer");
        world.register_component::<crate::InstancedMeshRenderer>("InstancedMeshRenderer");
        let toml = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "legacy"
format_version = 0

[[node]]
id = "11111111-1111-1111-1111-111111111111"
name = "Legacy"
dimension = "3d"

[node.components.{component}]
CastsShadows = false
"#
        );
        let err = acacia_node::load_node(&mut world, &registry, &toml)
            .expect_err("legacy CastsShadows in an authored .acacia file must fail clearly");
        let msg = err.to_string();
        assert!(msg.contains("CastsShadows"), "{component}: {msg}");
        assert!(msg.contains("ShadowCastingMode"), "{component}: {msg}");
    }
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

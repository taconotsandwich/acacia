#[cfg(feature = "dimension-3d")]
use crate::NodeFile;
use crate::{NodeComponentRegistry, NodeDimension, NodeError};
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::{Quaternion, Vector2, Vector3};
#[cfg(feature = "dimension-3d")]
use std::fs;
use uuid::Uuid;

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::transform2d::Transform2D;

#[cfg(feature = "dimension-3d")]
use crate::NODE_FILE_FORMAT as NODE_FORMAT;

use super::test_support::*;
use super::*;

#[cfg(feature = "dimension-3d")]
#[test]
fn save_excludes_entities_without_authored_identity() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let authored = spawn_3d(&mut world, Transform3D::default());
    let authored_id = world.assign_id(authored);
    let runtime = spawn_3d(&mut world, Transform3D::default());
    let despawned = spawn_3d(&mut world, Transform3D::default());
    world.assign_id(despawned);
    world.despawn(despawned);

    let tree = save_node(
        &world,
        &registry,
        Uuid::new_v4(),
        "Authored Only",
        &[authored, runtime, despawned],
    )
    .unwrap();

    assert_eq!(tree.nodes.len(), 1);
    assert_eq!(tree.nodes[0].id, authored_id);
    assert_eq!(world.get_entity_id(runtime), None);
}

/// Verify that `write_node_file` leaves no `.acacia.tmp` remnant file
/// after a successful write, and that the final file contains the expected
/// TOML content.
#[cfg(feature = "dimension-3d")]
#[test]
fn atomic_write_no_partial_file() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let entity = spawn_3d(&mut world, Transform3D::default());
    world.assign_id(entity);

    let node_file_id = Uuid::new_v4();
    let tree = save_node(&world, &registry, node_file_id, "AtomicWrite", &[entity]).unwrap();

    let dir = std::env::temp_dir();
    let target = dir.join(format!("acacia_test_{}.acacia", node_file_id.as_simple()));
    let tmp = target.with_extension("acacia.tmp");

    write_node_file(&target, &tree).expect("write_node_file must succeed");

    // Temp file must not exist after the atomic rename.
    assert!(
        !tmp.exists(),
        "temporary file {tmp:?} must be removed after atomic write"
    );

    // The target file must exist and contain valid TOML.
    assert!(target.exists(), "target file {target:?} must exist");
    let content = fs::read_to_string(&target).expect("target file must be readable");
    let parsed: NodeFile = toml::from_str(&content).expect("target file content must be valid TOML");
    assert_eq!(parsed.header.name, "AtomicWrite");

    let _ = fs::remove_file(&target);
}

/// Save a node file to TOML and snapshot the first 512 bytes of its content as
/// a hex string. This acts as a format regression guard: if the TOML header
/// structure changes, the snapshot will catch it.
///
/// Note: The header (format_version, node id, etc.) uses a fixed UUID
/// so the snapshot is deterministic.
#[cfg(feature = "dimension-3d")]
#[test]
fn binary_header_snapshot() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let entity = spawn_3d(&mut world, Transform3D::default());
    world.assign_specific_id(entity, Uuid::parse_str("aaaaaaaa-0000-0000-0000-000000000001").unwrap());

    let fixed_tree_id = Uuid::parse_str("bbbbbbbb-0000-0000-0000-000000000000").unwrap();
    let tree = save_node(&world, &registry, fixed_tree_id, "HeaderSnapshot", &[entity]).unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    let bytes = toml_str.as_bytes();
    let header_bytes = &bytes[..bytes.len().min(512)];
    let hex_header: String = header_bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ");

    insta::assert_snapshot!(hex_header);
}

/// Saving an entity with no dimension marker is refused: the kind is
/// unknown, so the serializer cannot decide the `dimension` key or transform.
#[cfg(feature = "dimension-3d")]
#[test]
fn save_rejects_entity_without_dimension_marker() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    // Spawn a transform-bearing entity WITHOUT a NodeDimension marker.
    let entity = world.spawn();
    let id = world.assign_id(entity);
    world.add_component(entity, Transform3D::default());

    let result = save_node(&world, &registry, Uuid::new_v4(), "Unmarked", &[entity]);
    assert!(
        matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
        "expected MarkerComponentMismatch, got {result:?}"
    );
}

/// A General-marked entity that carries a transform component is refused.
#[cfg(feature = "dimension-3d")]
#[test]
fn save_rejects_general_marker_with_transform() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let entity = world.spawn();
    let id = world.assign_id(entity);
    world.add_component(entity, NodeDimension::General);
    world.add_component(entity, Transform3D::default());

    let result = save_node(&world, &registry, Uuid::new_v4(), "BadGeneral", &[entity]);
    assert!(
        matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
        "expected MarkerComponentMismatch, got {result:?}"
    );
}

/// A 3D-marked entity missing its `Transform3D` component is refused.
#[test]
fn save_rejects_3d_marker_without_transform() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let entity = world.spawn();
    let id = world.assign_id(entity);
    world.add_component(entity, NodeDimension::D3);

    let result = save_node(&world, &registry, Uuid::new_v4(), "BadD3", &[entity]);
    assert!(
        matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
        "expected MarkerComponentMismatch, got {result:?}"
    );
}

/// A General-marked entity (no transform) saves to a strict node file whose node
/// carries `dimension = "general"` and neither transform table; loading it
/// back stamps the General marker and attaches no transform component.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn save_general_node_round_trip() {
    let mut world = World::new();
    let registry = NodeComponentRegistry::new();

    let entity = crate::plugin::create_node(&mut world, NodeDimension::General);
    let entity_id = world.assign_id(entity);

    let tree = save_node(&world, &registry, Uuid::new_v4(), "GeneralFile", &[entity]).unwrap();
    assert_eq!(tree.nodes[0].dimension.as_deref(), Some("general"));
    assert!(tree.nodes[0].transform_3d.is_none());
    assert!(tree.nodes[0].transform_2d.is_none());

    let toml_str = to_toml_string(&tree).unwrap();
    assert!(toml_str.contains("dimension = \"general\""));
    assert!(!toml_str.contains("[node.transform_3d]"));
    assert!(!toml_str.contains("[node.transform_2d]"));

    let mut reload = World::new();
    crate::plugin::register_node_runtime_components(&mut reload);
    crate::load::components::load_node(&mut reload, &registry, &toml_str).unwrap();
    let reloaded = reload.lookup_by_id(entity_id).unwrap();
    assert_eq!(
        crate::plugin::node_dimension(&reload, reloaded),
        Some(NodeDimension::General)
    );
    assert!(reload.get_component::<Transform3D>(reloaded).is_none());
    assert!(reload.get_component::<Transform2D>(reloaded).is_none());
}

/// A 3D node saves with `dimension = "3d"` and only a `[node.transform_3d]`
/// table (even at identity); a 2D node saves with `dimension = "2d"` and only
/// `[node.transform_2d]`. Each round-trips back to its marker and exactly its
/// matching transform component. (2D and 3D cannot share a file under the
/// strict edge rule, so they save to separate files.)
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn save_dimensional_nodes_round_trip() {
    let registry = NodeComponentRegistry::new();

    // --- 3D node at identity ---
    let mut world_3d = World::new();
    let e3 = crate::plugin::create_node(&mut world_3d, NodeDimension::D3);
    let id3 = world_3d.assign_id(e3);
    let tree3 = save_node(&world_3d, &registry, Uuid::new_v4(), "ThreeFile", &[e3]).unwrap();
    assert_eq!(tree3.nodes[0].dimension.as_deref(), Some("3d"));
    assert!(tree3.nodes[0].transform_3d.is_some());
    assert!(tree3.nodes[0].transform_2d.is_none());
    let toml3 = to_toml_string(&tree3).unwrap();
    assert!(toml3.contains("dimension = \"3d\""));
    assert!(toml3.contains("[node.transform_3d]"));
    assert!(!toml3.contains("[node.transform_2d]"));

    let mut reload_3d = World::new();
    crate::plugin::register_node_runtime_components(&mut reload_3d);
    crate::load::components::load_node(&mut reload_3d, &registry, &toml3).unwrap();
    let r3 = reload_3d.lookup_by_id(id3).unwrap();
    assert_eq!(crate::plugin::node_dimension(&reload_3d, r3), Some(NodeDimension::D3));
    assert!(reload_3d.get_component::<Transform3D>(r3).is_some());
    assert!(reload_3d.get_component::<Transform2D>(r3).is_none());

    // --- 2D node ---
    let mut world_2d = World::new();
    let e2 = crate::plugin::create_node(&mut world_2d, NodeDimension::D2);
    let id2 = world_2d.assign_id(e2);
    let tree2 = save_node(&world_2d, &registry, Uuid::new_v4(), "TwoFile", &[e2]).unwrap();
    assert_eq!(tree2.nodes[0].dimension.as_deref(), Some("2d"));
    assert!(tree2.nodes[0].transform_2d.is_some());
    assert!(tree2.nodes[0].transform_3d.is_none());
    let toml2 = to_toml_string(&tree2).unwrap();
    assert!(toml2.contains("dimension = \"2d\""));
    assert!(toml2.contains("[node.transform_2d]"));
    assert!(!toml2.contains("[node.transform_3d]"));

    let mut reload_2d = World::new();
    crate::plugin::register_node_runtime_components(&mut reload_2d);
    crate::load::components::load_node(&mut reload_2d, &registry, &toml2).unwrap();
    let r2 = reload_2d.lookup_by_id(id2).unwrap();
    assert_eq!(crate::plugin::node_dimension(&reload_2d, r2), Some(NodeDimension::D2));
    assert!(reload_2d.get_component::<Transform2D>(r2).is_some());
    assert!(reload_2d.get_component::<Transform3D>(r2).is_none());
}

/// A strict file with an explicit `dimension` key loads and re-saves with
/// the dimension preserved.
#[cfg(feature = "dimension-3d")]
#[test]
fn strict_file_resaves_with_dimension() {
    let registry = NodeComponentRegistry::new();
    let toml = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "StrictFile"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-0000000000bb"
name = "StrictRoot"
order = 0
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let mut world = World::new();
    crate::plugin::register_node_runtime_components(&mut world);
    crate::load::components::load_node(&mut world, &registry, toml).unwrap();
    let node_id = Uuid::parse_str("00000000-0000-0000-0000-0000000000bb").unwrap();
    let entity = world.lookup_by_id(node_id).unwrap();
    assert_eq!(crate::plugin::node_dimension(&world, entity), Some(NodeDimension::D3));

    let resaved = save_node(&world, &registry, Uuid::new_v4(), "StrictFile", &[entity]).unwrap();
    assert_eq!(resaved.nodes[0].dimension.as_deref(), Some("3d"));
    let resaved_toml = to_toml_string(&resaved).unwrap();
    assert!(resaved_toml.contains("dimension = \"3d\""));
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
fn sample_f32_node_files() -> (NodeFile, NodeFile) {
    use crate::node_component::DescriptorField;
    use acacia_api_desc as desc;
    use acacia_core::Color;
    use acacia_script_fields::field_map::{
        DYNAMIC_TAG_F32, DYNAMIC_TAG_VECTOR2, DynamicFieldEntry, DynamicFieldKind, FieldEntry, blob_to_value_table,
        dynamic_binary_to_value,
    };
    use acacia_script_host::export::FieldValue;

    #[derive(Debug, Clone, PartialEq, crate::NodeComponent, acacia_ecs::Component)]
    #[node_component(key = "acacia.test.F32Derived", category = Core)]
    struct F32Derived {
        #[node_component(rename = "Scalar")]
        scalar: f32,
        #[node_component(rename = "Pair")]
        pair: [f32; 2],
        #[node_component(rename = "Tint")]
        tint: Color,
    }

    #[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    struct F32Nested {
        factor: f32,
        tint: [f32; 4],
    }

    #[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
    struct F32Serde {
        scalar: f32,
        triple: [f32; 3],
        quad: [f32; 4],
        quat: [f32; 4],
        weights: Vec<f32>,
        nested: F32Nested,
    }

    let mut serde_desc = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.test.F32Serde").unwrap(),
        "F32Serde",
        "F32 Serde",
        desc::ComponentCategory::Core,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Any,
    );
    serde_desc.fields = vec![
        desc::field_descriptor!("scalar", "Scalar", desc::FieldType::F32),
        desc::field_descriptor!("triple", "Triple", desc::FieldType::Vec3),
        desc::field_descriptor!("quad", "Quad", desc::FieldType::Vec4),
        desc::field_descriptor!("quat", "Quat", desc::FieldType::Quat),
        desc::field_descriptor!(
            "weights",
            "Weights",
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::F32),
            },
        ),
        desc::field_descriptor!(
            "nested",
            "Nested",
            desc::FieldType::Table {
                fields: vec![
                    desc::field_descriptor!("factor", "Factor", desc::FieldType::F32),
                    desc::field_descriptor!("tint", "Tint", desc::FieldType::Color),
                ],
            },
        ),
    ];

    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(F32Derived::node_component_registration());
    registry.register_custom(crate::NodeComponentDescriptor::serde_with_default::<F32Serde>(
        "F32Serde",
        serde_desc.clone(),
    ));

    let mut world_3d = setup_world();
    world_3d.register_component::<F32Derived>("F32Derived");
    world_3d.register_component::<F32Serde>("F32Serde");
    let root_3d = spawn_3d(
        &mut world_3d,
        Transform3D::identity()
            .with_local_position(Vector3::new(0.3, -1.2, 0.1))
            .with_local_rotation(Quaternion::new(0.1, 0.2, 0.3, 0.9))
            .with_local_scale(Vector3::new(1.1, 0.7, 2.3)),
    );
    let root_3d_id = Uuid::parse_str("11111111-0000-0000-0000-000000000001").unwrap();
    world_3d.assign_specific_id(root_3d, root_3d_id);
    world_3d.add_component(
        root_3d,
        F32Derived {
            scalar: 0.3,
            pair: [0.1, -0.2],
            tint: Color::new(0.1, 0.3, 0.7, 0.9),
        },
    );
    world_3d.add_component(
        root_3d,
        F32Serde {
            scalar: 0.1,
            triple: [0.3, 0.7, -1.2],
            quad: [0.1, 0.2, 0.3, 0.4],
            quat: [0.1, 0.2, 0.3, 0.9],
            weights: vec![0.1, 0.3, -1.2],
            nested: F32Nested {
                factor: 0.7,
                tint: [0.2, 0.4, 0.6, 0.8],
            },
        },
    );

    let mut tree_3d = save_node(
        &world_3d,
        &registry,
        Uuid::parse_str("11111111-0000-0000-0000-000000000000").unwrap(),
        "F32Scene3D",
        &[root_3d],
    )
    .unwrap();

    // Managed C# fixed + dynamic script fields and native Rust script fields.
    let mut fixed_blob = Vec::new();
    for val in [
        0.3_f32, 0.1, 0.2, 0.3, -1.2, 0.7, 0.1, 0.2, 0.3, 0.4, 0.1, 0.2, 0.3, 0.9,
    ] {
        fixed_blob.extend_from_slice(&val.to_le_bytes());
    }
    let fixed_entries = vec![
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".into(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 8,
            ecs_offset: 4,
            name: "Offset2".into(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 9,
            ecs_offset: 12,
            name: "Offset3".into(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 10,
            ecs_offset: 24,
            name: "Offset4".into(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 11,
            ecs_offset: 40,
            name: "Spin".into(),
        },
    ];
    let mut managed_script = blob_to_value_table(&fixed_blob, &fixed_entries);
    let mut dyn_f32_bytes = Vec::new();
    dyn_f32_bytes.extend_from_slice(&2_i32.to_le_bytes());
    dyn_f32_bytes.extend_from_slice(&0.1_f32.to_le_bytes());
    dyn_f32_bytes.extend_from_slice(&0.3_f32.to_le_bytes());
    let dyn_f32_entry = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_F32,
        key_tag: 0,
        value_tag: 0,
        name: "Samples".into(),
    };
    managed_script.insert(
        "Samples".into(),
        dynamic_binary_to_value(&dyn_f32_bytes, &dyn_f32_entry).unwrap(),
    );
    let mut dyn_vec2_bytes = Vec::new();
    dyn_vec2_bytes.extend_from_slice(&1_i32.to_le_bytes());
    dyn_vec2_bytes.extend_from_slice(&0.1_f32.to_le_bytes());
    dyn_vec2_bytes.extend_from_slice(&(-1.2_f32).to_le_bytes());
    let dyn_vec2_entry = DynamicFieldEntry {
        element_tag: DYNAMIC_TAG_VECTOR2,
        name: "Path".into(),
        ..dyn_f32_entry
    };
    managed_script.insert(
        "Path".into(),
        dynamic_binary_to_value(&dyn_vec2_bytes, &dyn_vec2_entry).unwrap(),
    );
    tree_3d.nodes[0]
        .scripts
        .insert("Game.Mover".into(), acacia_binary::Value::Table(managed_script));

    let mut native_script = acacia_binary::Table::new();
    native_script.insert("pace".into(), 0.1_f32.to_authored());
    native_script.insert("aim".into(), acacia_core::Vector3::new(0.3, -1.2, 0.7).to_authored());
    native_script.insert(
        "turn".into(),
        acacia_core::Quaternion::new(0.1, 0.2, 0.3, 0.9).to_authored(),
    );
    tree_3d.nodes[0]
        .scripts
        .insert("game::NativeMover".into(), acacia_binary::Value::Table(native_script));

    // Instance node with transform, component, and script overrides.
    let mut inst = crate::file::NodeData::general(
        Uuid::parse_str("11111111-0000-0000-0000-000000000002").unwrap(),
        "Instanced",
    );
    inst.parent = Some(root_3d_id);
    inst.dimension = Some("3d".into());
    inst.transform_3d = Some(crate::TransformData3D {
        position: [0.1, 0.2, 0.3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
    });
    inst.instance = Some("assets/prefab.acacia".into());
    let mut override_comp_authored = acacia_binary::Table::new();
    override_comp_authored.insert("scalar".into(), 0.3_f32.encode_field());
    override_comp_authored.insert(
        "weights".into(),
        acacia_binary::Value::Array(vec![0.1_f32.encode_field(), (-1.2_f32).encode_field()]),
    );
    let override_payload =
        crate::file::encode_component_payload(&serde_desc, acacia_binary::Value::Table(override_comp_authored))
            .unwrap();
    let mut overrides = acacia_binary::Table::new();
    let mut override_comps = acacia_binary::Table::new();
    override_comps.insert(crate::file::component_storage_key(serde_desc.id), override_payload);
    overrides.insert("components".into(), acacia_binary::Value::Table(override_comps));
    let mut override_scripts = acacia_binary::Table::new();
    let mut override_mover = acacia_binary::Table::new();
    override_mover.insert("Speed".into(), 0.7_f32.to_authored());
    override_scripts.insert("Game.Mover".into(), acacia_binary::Value::Table(override_mover));
    overrides.insert("scripts".into(), acacia_binary::Value::Table(override_scripts));
    inst.overrides = Some(overrides);
    tree_3d.nodes.push(inst);

    // 2D node file with 2D transform.
    let mut world_2d = World::new();
    crate::plugin::register_node_runtime_components(&mut world_2d);
    let root_2d = crate::plugin::create_node(&mut world_2d, NodeDimension::D2);
    world_2d.assign_specific_id(
        root_2d,
        Uuid::parse_str("22222222-0000-0000-0000-000000000001").unwrap(),
    );
    world_2d.add_component(
        root_2d,
        Transform2D::identity()
            .with_local_position(Vector2::new(0.3, -1.2))
            .with_local_rotation(0.1)
            .with_local_scale(Vector2::new(1.1, 0.7)),
    );
    let tree_2d = save_node(
        &world_2d,
        &registry,
        Uuid::parse_str("22222222-0000-0000-0000-000000000000").unwrap(),
        "F32Scene2D",
        &[root_2d],
    )
    .unwrap();

    (tree_3d, tree_2d)
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn f32_bearing_node_files_match_recorded_bytes_without_text_scrubbing() {
    const RECORDED_3D: &str = r#"[node_file]
id = "11111111-0000-0000-0000-000000000000"
name = "F32Scene3D"
format_version = 0

[node_file.settings]

[[node]]
id = "11111111-0000-0000-0000-000000000001"
name = "Entity_11111111000000000000000000000001"
order = 0
dimension = "3d"

[node.transform_3d]
position = [
    0.3,
    -1.2,
    0.1,
]
rotation = [
    0.1,
    0.2,
    0.3,
    0.9,
]
scale = [
    1.1,
    0.7,
    2.3,
]

[node.components.31b15d28-3be7-5c20-85b1-f89025e23618.fields]
05305fe3-80b6-5a48-9790-1e4ac3f6ada9 = [
    0.1,
    -0.2,
]
5f6db758-22bc-5695-910c-955e9cf5f4a6 = 0.3
eb847d71-7310-56f6-987b-2aecd59a5b5d = [
    0.1,
    0.3,
    0.7,
    0.9,
]

[node.components.ebd2d4d0-4f32-5cce-bd85-1cab5d86b8b4.fields]
04fdc7ad-e8ff-5ab8-83ac-88b0d6049be9 = [
    0.1,
    0.2,
    0.3,
    0.9,
]
1e34a51b-ea93-586c-84f9-63827a1dbaee = [
    0.2,
    0.4,
    0.6,
    0.8,
]
457a8f00-3cce-5932-b499-6d70f54d5d01 = [
    0.3,
    0.7,
    -1.2,
]
4de19b49-2d7a-5004-85b8-960fccb1c063 = [
    0.1,
    0.3,
    -1.2,
]
56b74d64-7cce-51de-91de-e765784f3c68 = [
    0.1,
    0.2,
    0.3,
    0.4,
]
9824389e-eb0d-5376-b9f3-c8fd591388fb = 0.7
fdbb1166-d9dd-5054-b515-89a9fefae9e6 = 0.1

[node.scripts."Game.Mover"]
Offset2 = [
    0.1,
    0.2,
]
Offset3 = [
    0.3,
    -1.2,
    0.7,
]
Offset4 = [
    0.1,
    0.2,
    0.3,
    0.4,
]
Path = [[
    0.1,
    -1.2,
]]
Samples = [
    0.1,
    0.3,
]
Speed = 0.3
Spin = [
    0.1,
    0.2,
    0.3,
    0.9,
]

[node.scripts."game::NativeMover"]
aim = [
    0.3,
    -1.2,
    0.7,
]
pace = 0.1
turn = [
    0.1,
    0.2,
    0.3,
    0.9,
]

[[node]]
id = "11111111-0000-0000-0000-000000000002"
name = "Instanced"
order = 0
parent = "11111111-0000-0000-0000-000000000001"
dimension = "3d"
instance = "assets/prefab.acacia"

[node.transform_3d]
position = [
    0.1,
    0.2,
    0.3,
]
rotation = [
    0.0,
    0.0,
    0.0,
    1.0,
]
scale = [
    1.0,
    1.0,
    1.0,
]

[node.overrides.components.ebd2d4d0-4f32-5cce-bd85-1cab5d86b8b4.fields]
4de19b49-2d7a-5004-85b8-960fccb1c063 = [
    0.1,
    -1.2,
]
fdbb1166-d9dd-5054-b515-89a9fefae9e6 = 0.3

[node.overrides.scripts."Game.Mover"]
Speed = 0.7
"#;
    const RECORDED_2D: &str = r#"[node_file]
id = "22222222-0000-0000-0000-000000000000"
name = "F32Scene2D"
format_version = 0

[node_file.settings]

[[node]]
id = "22222222-0000-0000-0000-000000000001"
name = "Entity_22222222000000000000000000000001"
order = 0
dimension = "2d"

[node.transform_2d]
position = [
    0.3,
    -1.2,
]
rotation = 0.1
scale = [
    1.1,
    0.7,
]
"#;

    let (tree_3d, tree_2d) = sample_f32_node_files();
    assert_eq!(to_toml_string(&tree_3d).unwrap(), RECORDED_3D);
    assert_eq!(to_toml_string(&tree_2d).unwrap(), RECORDED_2D);
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn f64_values_in_components_and_scripts_are_saved_without_f32_rounding() {
    use crate::node_component::NodeComponent;
    use acacia_script_fields::field_map::{FieldEntry, blob_to_value_table};
    use acacia_script_host::export::FieldValue;

    #[derive(Debug, Clone, PartialEq, crate::NodeComponent, acacia_ecs::Component)]
    #[node_component(key = "acacia.test.F64Derived", category = Core)]
    struct F64Derived {
        #[node_component(rename = "ExactWidenedF32")]
        exact_widened_f32: f64,
        #[node_component(rename = "SubEpsilon")]
        sub_epsilon: f64,
        #[node_component(rename = "Precise")]
        precise: f64,
    }

    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(F64Derived::node_component_registration());

    let widened = f64::from(0.3_f32);
    let sub_eps = 1e-16_f64;
    let precise = 0.12345678901234568_f64;

    let mut world = World::new();
    crate::plugin::register_node_runtime_components(&mut world);
    world.register_component::<F64Derived>("F64Derived");
    let entity = crate::plugin::create_node(&mut world, NodeDimension::General);
    world.assign_specific_id(entity, Uuid::parse_str("33333333-0000-0000-0000-000000000001").unwrap());
    world.add_component(
        entity,
        F64Derived {
            exact_widened_f32: widened,
            sub_epsilon: sub_eps,
            precise,
        },
    );
    let mut tree = save_node(
        &world,
        &registry,
        Uuid::parse_str("33333333-0000-0000-0000-000000000000").unwrap(),
        "F64Scene",
        &[entity],
    )
    .unwrap();

    let mut fixed_f64_blob = Vec::new();
    fixed_f64_blob.extend_from_slice(&widened.to_le_bytes());
    let fixed_f64_entries = vec![FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: 3,
        ecs_offset: 0,
        name: "ExactF64".into(),
    }];
    tree.nodes[0].scripts.insert(
        "Game.Clock".into(),
        acacia_binary::Value::Table(blob_to_value_table(&fixed_f64_blob, &fixed_f64_entries)),
    );
    let mut native_f64 = acacia_binary::Table::new();
    native_f64.insert("exact".into(), widened.to_authored());
    tree.nodes[0]
        .scripts
        .insert("game::Clock".into(), acacia_binary::Value::Table(native_f64));

    let saved_toml = to_toml_string(&tree).unwrap();
    let reloaded = crate::parse_node_file(&saved_toml).unwrap();
    let comp_id = crate::file::component_storage_key(F64Derived::component_descriptor().id);
    let payload = crate::file::try_decode_component_payload(&comp_id, &reloaded.nodes[0].components[&comp_id]).unwrap();
    let fields = crate::file::decode_component_fields(&F64Derived::component_descriptor(), &payload.fields).unwrap();
    let decoded = F64Derived::decode_component(&acacia_binary::Value::Table(fields)).unwrap();

    assert_eq!(decoded.exact_widened_f32.to_bits(), widened.to_bits());
    assert_eq!(decoded.sub_epsilon.to_bits(), sub_eps.to_bits());
    assert_eq!(decoded.precise.to_bits(), precise.to_bits());
    assert_eq!(
        reloaded.nodes[0].scripts["Game.Clock"]["ExactF64"]
            .as_float()
            .unwrap()
            .to_bits(),
        widened.to_bits()
    );
    assert_eq!(
        reloaded.nodes[0].scripts["game::Clock"]["exact"]
            .as_float()
            .unwrap()
            .to_bits(),
        widened.to_bits()
    );
}

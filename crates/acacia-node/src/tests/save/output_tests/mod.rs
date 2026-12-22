use super::output::clean_f32_floats_in_toml;
#[cfg(feature = "dimension-3d")]
use crate::NodeFile;
use crate::{NodeComponentRegistry, NodeDimension, NodeError};
#[cfg(feature = "dimension-3d")]
use std::fs;
use uuid::Uuid;

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::transform2d::Transform2D;

#[cfg(feature = "dimension-3d")]
use crate::NODE_FILE_FORMAT as NODE_FORMAT;

use super::test_support::*;
use super::*;

#[test]
fn float_cleanup_does_not_rewrite_strings() {
    let input = r#"
value = 0.30000001192092896
name = "0.30000001192092896"
literal = '0.30000001192092896'
multi = """
0.30000001192092896
"""
"#;

    let cleaned = clean_f32_floats_in_toml(input);

    assert!(cleaned.contains("value = 0.3"));
    assert!(cleaned.contains(r#"name = "0.30000001192092896""#));
    assert!(cleaned.contains("literal = '0.30000001192092896'"));
    assert!(cleaned.contains("0.30000001192092896\n\"\"\""));
}

#[test]
fn float_cleanup_writes_f32_noise_in_its_shortest_form() {
    assert_eq!(
        clean_f32_floats_in_toml("value = 0.30000001192092896\n"),
        "value = 0.3\n"
    );
    assert_eq!(
        clean_f32_floats_in_toml("value = -1.2000000476837158\n"),
        "value = -1.2\n"
    );
    assert_eq!(
        clean_f32_floats_in_toml("value = 0.1234567891234\n"),
        "value = 0.1234567891234\n",
        "a value no f32 rounds to stays as written"
    );
}

#[test]
fn float_cleanup_keeps_text_in_any_script() {
    assert_eq!(
        clean_f32_floats_in_toml(
            "name = \"château 城 🏰\"\nliteral = 'é'\nmulti = \"\"\"ü\"\"\"\nvalue = 0.30000001192092896 # größer\n"
        ),
        "name = \"château 城 🏰\"\nliteral = 'é'\nmulti = \"\"\"ü\"\"\"\nvalue = 0.3 # größer\n"
    );
}

#[test]
fn float_cleanup_leaves_digits_inside_bare_keys() {
    let input = "a_0.30000001192092896 = 1\nb0.30000001192092896 = 2\n";
    assert_eq!(clean_f32_floats_in_toml(input), input);
}

#[test]
fn float_cleanup_preserves_odd_strings_escaped_quotes_and_triple_strings() {
    let odd_string = "name = \"a\"\nvalue = 0.30000001192092896\n";
    assert_eq!(clean_f32_floats_in_toml(odd_string), "name = \"a\"\nvalue = 0.3\n");

    let escaped_quote = "name = \"a\\\"b\"\nvalue = 0.30000001192092896\n";
    assert_eq!(
        clean_f32_floats_in_toml(escaped_quote),
        "name = \"a\\\"b\"\nvalue = 0.3\n"
    );

    let triple_with_quote = "multi = \"\"\"prefix \" 0.30000001192092896\"\"\"\nvalue = 0.30000001192092896\n";
    assert_eq!(
        clean_f32_floats_in_toml(triple_with_quote),
        "multi = \"\"\"prefix \" 0.30000001192092896\"\"\"\nvalue = 0.3\n"
    );
}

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

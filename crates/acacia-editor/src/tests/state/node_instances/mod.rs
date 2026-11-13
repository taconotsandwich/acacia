use super::*;
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeHeader, NodeSettings, TransformData3D};
use uuid::Uuid;

use crate::state::test_project_import::publish_node_artifact;

fn test_node_file(root_name: &str) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: root_name.to_string(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: root_name.into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

fn authored_node_toml(root_name: &str) -> String {
    toml::to_string_pretty(&test_node_file(root_name)).expect("serialize node file")
}

fn packed_node_bytes(root_name: &str) -> Vec<u8> {
    acacia_node::binary::write_binary(&test_node_file(root_name)).expect("pack node file")
}

#[test]
fn resolves_literal_project_relative_path() {
    let project = tempfile::tempdir().unwrap();
    let node_dir = project.path().join("world");
    std::fs::create_dir_all(&node_dir).unwrap();
    std::fs::write(node_dir.join("hero.acacia"), authored_node_toml("Hero")).unwrap();

    let mut cache = HashMap::new();
    let resolved = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        "world/hero.acacia",
        &[],
    )
    .expect("literal path resolves");
    assert_eq!(resolved.header.name, "Hero");
    assert_eq!(resolved.nodes.len(), 1);
}

#[test]
fn resolves_registered_imported_primary_as_packed_node() {
    let project = tempfile::tempdir().unwrap();
    publish_node_artifact(
        project.path(),
        "assets/hero.fbx",
        None,
        &packed_node_bytes("ImportedPrimary"),
    );

    let mut cache = HashMap::new();
    let resolved = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        "assets/hero.fbx",
        &[],
    )
    .expect("registered imported primary resolves from packed output");
    assert_eq!(resolved.header.name, "ImportedPrimary");
}

#[test]
fn imported_toml_bytes_are_not_retried_as_authored_source() {
    let project = tempfile::tempdir().unwrap();
    publish_node_artifact(
        project.path(),
        "assets/wrong-format.fbx",
        None,
        authored_node_toml("WrongFormat").as_bytes(),
    );

    let mut cache = HashMap::new();
    let error = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        "assets/wrong-format.fbx",
        &[],
    )
    .expect_err("imported TOML must not be reparsed as authored source");
    assert!(matches!(error, NodeError::BinaryDe(_)));
}

#[test]
fn resolves_fragment_path_from_project_import_store() {
    let project = tempfile::tempdir().unwrap();
    publish_node_artifact(
        project.path(),
        "assets/hero.fbx",
        Some("node.acacia"),
        &packed_node_bytes("ImportedHero"),
    );

    let mut cache = HashMap::new();
    let resolved = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        "assets/hero.fbx#node.acacia",
        &[],
    )
    .expect("fragment path resolves from cache");
    assert_eq!(resolved.header.name, "ImportedHero");
    assert_eq!(resolved.nodes[0].name, "ImportedHero".into());
}

#[test]
fn fragment_path_requires_exact_registry_spelling() {
    let project = tempfile::tempdir().unwrap();
    publish_node_artifact(
        project.path(),
        "assets/hero.fbx",
        Some("node.acacia"),
        &packed_node_bytes("Hero"),
    );

    let mut cache = HashMap::new();
    for alternate in [
        "hero.fbx#node.acacia",
        "/assets/hero.fbx#node.acacia",
        "project:///assets/hero.fbx#node.acacia",
        "other://assets/hero.fbx#node.acacia",
    ] {
        let error = resolve_node_asset(
            &project.path().to_string_lossy(),
            &mut cache,
            alternate,
            &[],
        )
        .expect_err("alternate registry spelling must be rejected");
        assert!(matches!(error, NodeError::Io(_)));
    }
}

#[test]
fn fragment_path_missing_artifact_errors_without_panic() {
    let project = tempfile::tempdir().unwrap();
    let (_, output_path) = publish_node_artifact(
        project.path(),
        "assets/hero.fbx",
        Some("node.acacia"),
        &packed_node_bytes("Hero"),
    );
    std::fs::remove_file(output_path).unwrap();
    let mut cache = HashMap::new();
    let err = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        "assets/hero.fbx#node.acacia",
        &[],
    )
    .expect_err("missing artifact must error");
    assert!(
        err.to_string().contains("project import store"),
        "error should identify the authoritative store read: {err}"
    );
}

#[test]
fn fragment_path_unknown_subasset_errors() {
    let project = tempfile::tempdir().unwrap();
    let mut cache = HashMap::new();
    let err = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        "assets/ghost.fbx#node.acacia",
        &[],
    )
    .expect_err("unknown sub-asset must error");
    assert!(
        err.to_string().contains("no registered asset"),
        "error should report the unknown sub-asset: {err}"
    );
}

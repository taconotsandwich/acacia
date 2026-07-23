use super::*;
use acacia_asset::{
    hash_file, target_cache_path, target_import_manifest_path, DependencySnapshot,
    FingerprintInput, ImportManifest, ImportRecord, ManifestOutput,
};
use acacia_node::{NodeData, NodeHeader, NodeSettings, Transform3DData};
use uuid::Uuid;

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
            name: root_name.to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(Transform3DData::default()),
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

fn node_entry(id: &AssetId, path: &str) -> AssetEntry {
    AssetEntry::new(id.to_string(), "node", "Node", path)
}

fn write_manifest_output(
    cache_dir: &Path,
    id: AssetId,
    subasset: Option<&str>,
    output_path: &Path,
) {
    let target = ImportTarget::default();
    let mut manifest = ImportManifest::new();
    manifest
        .upsert(ImportRecord {
            source_path: "assets/hero.fbx".to_string(),
            importer_id: "test.model".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: "test-fingerprint".to_string(),
            fingerprint_inputs: Vec::<FingerprintInput>::new(),
            dependency_snapshots: Vec::<DependencySnapshot>::new(),
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: subasset.map(str::to_string),
                type_name: "Node".to_string(),
                output_path: output_path.to_string_lossy().to_string(),
                output_hash: if output_path.is_file() {
                    hash_file(output_path).unwrap()
                } else {
                    "missing-output".to_string()
                },
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    let manifest_path = target_import_manifest_path(cache_dir, &target);
    std::fs::create_dir_all(manifest_path.parent().unwrap()).unwrap();
    std::fs::write(manifest_path, manifest.to_toml().unwrap()).unwrap();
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
        &[],
        "world/hero.acacia",
    )
    .expect("literal path resolves");
    assert_eq!(resolved.header.name, "Hero");
    assert_eq!(resolved.nodes.len(), 1);
}

#[test]
fn resolves_registered_imported_primary_as_packed_node() {
    let project = tempfile::tempdir().unwrap();
    let id = AssetId::new();
    let cache_dir = project_import_cache_dir(project.path());
    let cache_path = target_cache_path(&cache_dir, &ImportTarget::default(), id);
    std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    std::fs::write(&cache_path, packed_node_bytes("ImportedPrimary")).unwrap();
    write_manifest_output(&cache_dir, id, None, &cache_path);

    let assets = vec![node_entry(&id, "assets/hero.fbx")];
    let mut cache = HashMap::new();
    let resolved = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        &assets,
        "assets/hero.fbx",
    )
    .expect("registered imported primary resolves from packed output");
    assert_eq!(resolved.header.name, "ImportedPrimary");
}

#[test]
fn imported_toml_bytes_are_not_retried_as_authored_source() {
    let project = tempfile::tempdir().unwrap();
    let id = AssetId::new();
    let cache_dir = project_import_cache_dir(project.path());
    let cache_path = target_cache_path(&cache_dir, &ImportTarget::default(), id);
    std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    std::fs::write(&cache_path, authored_node_toml("WrongFormat")).unwrap();
    write_manifest_output(&cache_dir, id, None, &cache_path);

    let assets = vec![node_entry(&id, "assets/wrong-format.fbx")];
    let mut cache = HashMap::new();
    let error = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        &assets,
        "assets/wrong-format.fbx",
    )
    .expect_err("imported TOML must not be reparsed as authored source");
    assert!(matches!(error, NodeError::BinaryDe(_)));
}

#[test]
fn resolves_fragment_path_from_import_cache() {
    let project = tempfile::tempdir().unwrap();
    let id = AssetId::new();
    let cache_dir = project_import_cache_dir(project.path());
    let cache_path = target_cache_path(&cache_dir, &ImportTarget::default(), id);
    std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    std::fs::write(&cache_path, packed_node_bytes("ImportedHero")).unwrap();
    write_manifest_output(&cache_dir, id, Some("node.acacia"), &cache_path);

    let assets = vec![node_entry(&id, "assets/hero.fbx#node.acacia")];
    let mut cache = HashMap::new();
    let resolved = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        &assets,
        "assets/hero.fbx#node.acacia",
    )
    .expect("fragment path resolves from cache");
    assert_eq!(resolved.header.name, "ImportedHero");
    assert_eq!(resolved.nodes[0].name, "ImportedHero");
}

#[test]
fn fragment_path_requires_exact_registry_spelling() {
    let project = tempfile::tempdir().unwrap();
    let id = AssetId::new();
    let cache_dir = project_import_cache_dir(project.path());
    let cache_path = target_cache_path(&cache_dir, &ImportTarget::default(), id);
    std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    std::fs::write(&cache_path, packed_node_bytes("Hero")).unwrap();
    write_manifest_output(&cache_dir, id, Some("node.acacia"), &cache_path);

    let assets = vec![node_entry(&id, "assets/hero.fbx#node.acacia")];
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
            &assets,
            alternate,
        )
        .expect_err("alternate registry spelling must be rejected");
        assert!(matches!(error, NodeError::Io(_)));
    }
}

#[test]
fn fragment_path_missing_cache_file_errors_without_panic() {
    let project = tempfile::tempdir().unwrap();
    let id = AssetId::new();
    let cache_dir = project_import_cache_dir(project.path());
    let cache_path = target_cache_path(&cache_dir, &ImportTarget::default(), id);
    write_manifest_output(&cache_dir, id, Some("node.acacia"), &cache_path);
    let assets = vec![node_entry(&id, "assets/hero.fbx#node.acacia")];
    let mut cache = HashMap::new();
    let err = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        &assets,
        "assets/hero.fbx#node.acacia",
    )
    .expect_err("missing cache file must error");
    assert!(
        err.to_string().contains("manifest output"),
        "error should name the missing recorded output: {err}"
    );
}

#[test]
fn fragment_path_unknown_subasset_errors() {
    let project = tempfile::tempdir().unwrap();
    let mut cache = HashMap::new();
    let err = resolve_node_asset(
        &project.path().to_string_lossy(),
        &mut cache,
        &[],
        "assets/ghost.fbx#node.acacia",
    )
    .expect_err("unknown sub-asset must error");
    assert!(
        err.to_string().contains("no registered asset"),
        "error should report the unknown sub-asset: {err}"
    );
}

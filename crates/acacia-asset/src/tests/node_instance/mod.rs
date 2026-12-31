use super::*;
use crate::{
    AssetKey, AssetRegistry, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportRole,
    ImporterActionIdentity, ImporterBinding, ImporterImplementation, ImporterSettings, ManifestOutput,
    ProjectImportStore, hash_bytes,
};

fn target() -> ImportTarget {
    ImportTarget::standard("linux", ImportRole::Client).unwrap()
}

fn write_imported_node(
    project_root: &Path,
    bytes: &[u8],
    type_name: &str,
) -> (acacia_core::AssetId, ProjectImportStore) {
    let target = target();
    let mut registry = AssetRegistry::new();
    let source_id = registry
        .register_imported_source(
            "assets/hero.model",
            "acacia.asset.model",
            ImporterBinding::new("model", ImporterSettings::empty()).unwrap(),
        )
        .unwrap();
    let node_id = registry
        .register_generated_subasset(source_id, "node.acacia", type_name)
        .unwrap();

    let mut write = ProjectImportStore::begin_write(project_root).unwrap();
    *write.registry_mut() = registry;
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join("hero-node.bin");
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let prepared_output = prepared.outputs().next().expect("prepared output");
    let object_sha256 = prepared_output.object_sha256().to_owned();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(source_id, AssetKey::project("hero.model").unwrap(), hash_bytes(b"hero"))
                    .unwrap(),
                Vec::new(),
                Vec::new(),
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "model",
                    "1",
                    "default",
                    "acacia-asset",
                    "test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![
                ManifestOutput {
                    asset_id: source_id,
                    subasset: None,
                    type_name: "acacia.asset.model".to_owned(),
                    object_sha256: object_sha256.clone(),
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
                ManifestOutput {
                    asset_id: node_id,
                    subasset: Some("node.acacia".to_owned()),
                    type_name: type_name.to_owned(),
                    object_sha256,
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
            ],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    (node_id, write.commit().unwrap())
}

#[test]
fn authored_and_imported_sources_use_their_exact_representations() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(project.path().join("assets/worlds")).unwrap();
    std::fs::write(
        project.path().join("assets/worlds/authored.acacia"),
        "[node_file]\nname = \"authored\"\n",
    )
    .unwrap();
    let (_, store) = write_imported_node(project.path(), b"packed-node", "acacia.node.nodeasset");

    assert_eq!(
        resolve_node_instance_source(project.path(), &store, &target(), "assets/worlds/authored.acacia",).unwrap(),
        ResolvedNodeInstanceSource::AuthoredToml("[node_file]\nname = \"authored\"\n".to_owned())
    );
    assert_eq!(
        resolve_node_instance_source(project.path(), &store, &target(), "assets/hero.model#node.acacia",).unwrap(),
        ResolvedNodeInstanceSource::ImportedPacked(b"packed-node".to_vec())
    );
}

#[test]
fn imported_sources_require_node_type_and_project_relative_paths() {
    let project = tempfile::tempdir().unwrap();
    let (_, store) = write_imported_node(project.path(), b"not-node", "acacia.mesh.mesh");
    let wrong_type =
        resolve_node_instance_source(project.path(), &store, &target(), "assets/hero.model#node.acacia").unwrap_err();
    assert_eq!(wrong_type.kind(), io::ErrorKind::InvalidData);

    let traversal = resolve_node_instance_source(project.path(), &store, &target(), "../outside.acacia").unwrap_err();
    assert_eq!(traversal.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn a_failed_load_names_the_published_object_behind_a_node_source() {
    let project = tempfile::tempdir().unwrap();
    let (node_id, store) = write_imported_node(project.path(), b"packed-node", "acacia.node.nodeasset");
    let object_sha256 = store
        .manifest(&target())
        .and_then(|manifest| manifest.output(node_id))
        .unwrap()
        .object_sha256
        .clone();
    let resolver = ProjectNodeInstanceSourceResolver::from_store(project.path(), target(), store);

    assert_eq!(
        resolver.failed_load("assets/hero.model#node.acacia", "bad header"),
        Some(crate::FailedLoad {
            asset_id: node_id,
            object_sha256,
            message: "bad header".to_owned(),
        })
    );
    assert_eq!(
        resolver.failed_load("assets/missing.model#node.acacia", "bad header"),
        None
    );
    assert_eq!(
        resolver
            .store()
            .failed_load(&ImportTarget::editor(), node_id, "bad header"),
        None,
        "a target that publishes nothing for the asset has no failed load"
    );
}

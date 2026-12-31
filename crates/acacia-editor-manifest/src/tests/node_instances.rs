use std::path::Path;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, Sha256Digest, hash_bytes,
};
use acacia_node::NodeInstanceResolver;

use super::ProjectRegistryResolver;

/// Publish `bytes` as the Node asset the import of `assets/hero.node`
/// produced, and answer its id and the object the bytes are stored as.
fn published_node(project: &Path, bytes: &[u8]) -> (String, Sha256Digest) {
    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let id = write
        .registry_mut()
        .register_authored_source("assets/hero.node", "acacia.node.nodeasset")
        .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.bin"));
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let object = prepared.outputs().next().unwrap().object_sha256().clone();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(id, AssetKey::project("assets/hero.node").unwrap(), hash_bytes(b"hero")).unwrap(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "test-node",
            "1",
            "1",
            "acacia-editor-manifest-tests",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action,
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: "acacia.node.nodeasset".to_owned(),
                object_sha256: object.clone(),
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    (id.to_string(), object)
}

#[test]
fn an_imported_node_that_does_not_decode_fails_and_is_kept_once() {
    let project = tempfile::tempdir().unwrap();
    let (id, object) = published_node(project.path(), b"written by an older engine");
    let mut resolver = ProjectRegistryResolver::open(project.path(), ImportTarget::default()).unwrap();

    assert!(resolver.resolve("assets/hero.node").is_err());

    let failed = resolver.take_failed_loads();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(
        (failed[0].asset_id.to_string(), &failed[0].object_sha256),
        (id, &object)
    );
    assert!(!failed[0].message.is_empty());
    assert!(
        resolver.take_failed_loads().is_empty(),
        "a failed load is handed over once"
    );
}

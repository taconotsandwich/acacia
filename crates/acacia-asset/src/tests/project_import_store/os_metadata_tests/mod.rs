use acacia_core::AssetId;

use super::*;
use crate::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportRole,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput, Sha256Digest,
    hash_bytes,
};

fn target() -> ImportTarget {
    ImportTarget::standard("linux", ImportRole::Client).expect("test target")
}

fn action(
    source_path: &str,
    asset_id: AssetId,
    target: &ImportTarget,
    bytes: &[u8],
) -> ImportActionIdentity {
    ImportActionIdentity::new(
        ImportPrimaryInput::new(
            asset_id,
            AssetKey::project(source_path).expect("project asset key"),
            hash_bytes(bytes),
        )
        .expect("primary input"),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "test",
            "1",
            "default",
            "acacia-asset",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .expect("importer identity"),
    )
    .expect("action identity")
}

fn add_output(
    write: &mut ProjectImportWrite,
    target: &ImportTarget,
    source_path: &str,
    bytes: &[u8],
) -> (AssetId, Sha256Digest) {
    let asset_id = write
        .registry_mut()
        .register_authored_source(source_path, "TestAsset")
        .expect("register source");
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let staged = savepoint.output_dir().join(format!("{asset_id}.bin"));
    std::fs::write(&staged, bytes).expect("write staged output");
    let prepared = savepoint
        .prepare(core::slice::from_ref(&staged))
        .expect("prepare savepoint");
    let digest = prepared
        .outputs()
        .next()
        .expect("prepared output")
        .object_sha256()
        .clone();
    write
        .manifest_mut(target)
        .upsert(ImportRecord {
            action: action(source_path, asset_id, target, bytes),
            outputs: vec![ManifestOutput {
                asset_id,
                subasset: None,
                type_name: "TestAsset".to_owned(),
                object_sha256: digest.clone(),
                dependencies: Vec::new(),
            }],
        })
        .expect("upsert manifest record");
    write
        .publish_savepoint(prepared)
        .expect("publish savepoint");
    (asset_id, digest)
}

#[test]
fn store_ignores_os_metadata_regular_file_in_objects() {
    let project = tempfile::tempdir().expect("project");
    let active = target();
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
    let (asset_id, _) = add_output(&mut write, &active, "assets/data/item.bin", b"payload");
    let committed = write.commit().expect("commit generation");
    let before = committed
        .read_output(&active, asset_id)
        .expect("read before");
    std::fs::write(
        committed.root().join("objects/.DS_Store"),
        b"finder metadata",
    )
    .expect("write metadata file");

    let reopened = ProjectImportStore::open(project.path()).expect("reopen with metadata file");
    assert_eq!(
        reopened.read_output(&active, asset_id).expect("read after"),
        before
    );
}

#[test]
fn store_rejects_os_metadata_directory_in_objects() {
    let project = tempfile::tempdir().expect("project");
    let store = ProjectImportStore::begin_write(project.path())
        .expect("begin write")
        .commit()
        .expect("commit generation");
    std::fs::create_dir_all(store.root().join("objects/.DS_Store"))
        .expect("create metadata directory");

    let error = ProjectImportStore::open(project.path())
        .err()
        .expect("reject metadata directory");
    assert!(
        error
            .to_string()
            .contains("unknown project import object algorithm entry")
    );
}

#[test]
fn store_ignores_os_metadata_regular_files_in_generation() {
    let project = tempfile::tempdir().expect("project");
    let active = target();
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
    let (asset_id, _) = add_output(&mut write, &active, "assets/data/item.bin", b"payload");
    let committed = write.commit().expect("commit generation");
    let generation = committed
        .generation_sha256()
        .expect("generation digest")
        .to_owned();
    let generation_dir = committed
        .root()
        .join("generations")
        .join(generation.as_str());
    std::fs::write(generation_dir.join("Thumbs.db"), b"thumbnail metadata")
        .expect("write generation metadata file");
    std::fs::write(
        generation_dir.join("manifests/.localized"),
        b"localization metadata",
    )
    .expect("write manifest metadata file");

    let reopened = ProjectImportStore::open(project.path()).expect("reopen with metadata files");
    assert_eq!(
        reopened
            .registry()
            .lookup_by_path("assets/data/item.bin")
            .map(|entry| entry.id()),
        Some(asset_id)
    );
    assert_eq!(
        reopened
            .read_output(&active, asset_id)
            .expect("read output"),
        Some(b"payload".to_vec())
    );
}

#[test]
fn garbage_collection_ignores_os_metadata_regular_files_in_object_tree() {
    let project = tempfile::tempdir().expect("project");
    let active = target();
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
    let (asset_id, digest) = add_output(
        &mut write,
        &active,
        "assets/data/item.bin",
        b"referenced payload",
    );
    let committed = write.commit().expect("commit generation");
    let objects_metadata = committed.root().join("objects/.DS_Store");
    let sha256_metadata = committed.root().join("objects/sha256/Thumbs.db");
    let prefix_metadata = committed
        .object_path(&digest)
        .parent()
        .expect("object prefix")
        .join(".localized");
    for path in [&objects_metadata, &sha256_metadata, &prefix_metadata] {
        std::fs::write(path, b"os metadata").expect("write metadata file");
    }

    let mut collector =
        ProjectImportStore::begin_write(project.path()).expect("begin garbage collection");
    assert_eq!(
        collector
            .collect_unreferenced_objects()
            .expect("collect unreferenced objects"),
        0
    );
    drop(collector);

    for path in [&objects_metadata, &sha256_metadata, &prefix_metadata] {
        assert_eq!(
            std::fs::read(path).expect("metadata file survives collection"),
            b"os metadata"
        );
    }
    let reopened = ProjectImportStore::open(project.path()).expect("reopen after collection");
    assert_eq!(
        reopened
            .read_output(&active, asset_id)
            .expect("read output"),
        Some(b"referenced payload".to_vec())
    );
}

#[test]
fn garbage_collection_ignores_os_metadata_regular_file_in_generations() {
    let project = tempfile::tempdir().expect("project");
    let active = target();
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
    let (asset_id, _) = add_output(
        &mut write,
        &active,
        "assets/data/item.bin",
        b"referenced payload",
    );
    let committed = write.commit().expect("commit generation");
    let metadata = committed.root().join("generations/.DS_Store");
    std::fs::write(&metadata, b"finder metadata").expect("write metadata file");

    let mut collector =
        ProjectImportStore::begin_write(project.path()).expect("begin garbage collection");
    assert_eq!(
        collector
            .collect_unreferenced_objects()
            .expect("collect unreferenced objects"),
        0
    );
    drop(collector);

    assert_eq!(
        std::fs::read(&metadata).expect("metadata file survives collection"),
        b"finder metadata"
    );
    let reopened = ProjectImportStore::open(project.path()).expect("reopen after collection");
    assert_eq!(
        reopened
            .read_output(&active, asset_id)
            .expect("read output"),
        Some(b"referenced payload".to_vec())
    );
}

#[test]
fn garbage_collection_rejects_os_metadata_directory_in_generations() {
    let project = tempfile::tempdir().expect("project");
    let store = ProjectImportStore::begin_write(project.path())
        .expect("begin write")
        .commit()
        .expect("commit generation");
    std::fs::create_dir_all(store.root().join("generations/.DS_Store"))
        .expect("create metadata directory");

    let error = ProjectImportStore::begin_write(project.path())
        .expect("begin garbage collection")
        .collect_unreferenced_objects()
        .expect_err("reject metadata directory");
    assert!(
        error
            .to_string()
            .contains("project import generation entry")
    );
}

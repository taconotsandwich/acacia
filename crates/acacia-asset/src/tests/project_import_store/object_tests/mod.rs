use std::path::Path;

use acacia_core::AssetId;

use super::*;
use crate::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportRole,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput, Sha256Digest,
    hash_bytes,
};

fn target(platform: &str) -> ImportTarget {
    ImportTarget::standard(platform, ImportRole::Client).expect("target")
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
            AssetKey::project(source_path).unwrap(),
            hash_bytes(bytes),
        )
        .unwrap(),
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
        .unwrap(),
    )
    .unwrap()
}

fn publish_bytes(write: &ProjectImportWrite, file_name: &str, bytes: &[u8]) -> Sha256Digest {
    let savepoint = write.begin_savepoint().expect("savepoint");
    let staged = savepoint.output_dir().join(file_name);
    std::fs::write(&staged, bytes).expect("staged output");
    let prepared = savepoint.prepare(&[staged]).expect("prepare");
    let object_sha256 = prepared
        .outputs()
        .next()
        .expect("prepared output")
        .object_sha256()
        .clone();
    write.publish_savepoint(prepared).expect("publish");
    object_sha256
}

fn publish_record(
    write: &mut ProjectImportWrite,
    target: &ImportTarget,
    source_path: &str,
    asset_id: AssetId,
    bytes: &[u8],
) -> Sha256Digest {
    let object_sha256 = publish_bytes(write, &format!("{asset_id}.bin"), bytes);
    write
        .manifest_mut(target)
        .upsert(ImportRecord {
            action: action(source_path, asset_id, target, bytes),
            outputs: vec![ManifestOutput {
                asset_id,
                subasset: None,
                type_name: "TestAsset".to_owned(),
                object_sha256: object_sha256.clone(),
                dependencies: Vec::new(),
            }],
        })
        .expect("manifest record");
    object_sha256
}

fn object_count(project: &Path) -> usize {
    let root = project.join("caches/imports/objects/sha256");
    std::fs::read_dir(root)
        .expect("digest prefixes")
        .map(|prefix| {
            std::fs::read_dir(prefix.expect("prefix").path())
                .expect("prefix entries")
                .count()
        })
        .sum()
}

#[test]
fn current_object_algorithm_layout_accepts_empty_creation_window() {
    let project = tempfile::tempdir().expect("project");
    let objects = project.path().join("caches/imports/objects");
    std::fs::create_dir_all(&objects).expect("empty objects directory");
    ProjectImportStore::open(project.path()).expect("empty creation window");
    std::fs::create_dir(objects.join("sha256")).expect("SHA-256 directory");
    ProjectImportStore::open(project.path()).expect("current object layout");
}

#[test]
fn unknown_object_algorithm_entry_is_rejected() {
    let project = tempfile::tempdir().expect("project");
    std::fs::create_dir_all(project.path().join("caches/imports/objects/md5"))
        .expect("unknown algorithm directory");
    assert!(ProjectImportStore::open(project.path()).is_err());
}

#[cfg(unix)]
#[test]
fn symlinked_sha256_algorithm_directory_is_rejected() {
    let project = tempfile::tempdir().expect("project");
    let outside = tempfile::tempdir().expect("outside");
    let objects = project.path().join("caches/imports/objects");
    std::fs::create_dir_all(&objects).expect("objects directory");
    std::os::unix::fs::symlink(outside.path(), objects.join("sha256")).expect("SHA-256 symlink");
    assert!(ProjectImportStore::open(project.path()).is_err());
}

#[test]
fn identical_bytes_across_assets_targets_and_reimports_share_one_object() {
    let project = tempfile::tempdir().expect("project");
    let linux = target("linux");
    let android = target("android");
    let mut first = ProjectImportStore::begin_write(project.path()).expect("write");
    let first_id = first
        .registry_mut()
        .register_authored_source("assets/first.bin", "TestAsset")
        .expect("first source");
    let second_id = first
        .registry_mut()
        .register_authored_source("assets/second.bin", "TestAsset")
        .expect("second source");
    let first_digest = publish_record(&mut first, &linux, "assets/first.bin", first_id, b"shared");
    let second_digest = publish_record(
        &mut first,
        &android,
        "assets/second.bin",
        second_id,
        b"shared",
    );
    assert_eq!(first_digest, second_digest);
    let first_store = first.commit().expect("first generation");
    let generation = first_store.generation_sha256().expect("generation").clone();
    let expected = first_store
        .root()
        .join("objects/sha256")
        .join(&first_digest.as_str()[..2])
        .join(first_digest.as_str());
    assert_eq!(first_store.object_path(&first_digest), expected);
    assert_eq!(object_count(project.path()), 1);

    let mut second = ProjectImportStore::begin_write(project.path()).expect("write");
    assert_eq!(
        publish_record(&mut second, &linux, "assets/first.bin", first_id, b"shared"),
        first_digest
    );
    assert_eq!(
        publish_record(
            &mut second,
            &android,
            "assets/second.bin",
            second_id,
            b"shared"
        ),
        first_digest
    );
    let second_store = second.commit().expect("second generation");
    assert_eq!(second_store.generation_sha256(), Some(&generation));
    assert_eq!(object_count(project.path()), 1);
}

#[test]
fn distinct_bytes_publish_two_objects() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("write");
    let first_id = write
        .registry_mut()
        .register_authored_source("assets/first.bin", "TestAsset")
        .expect("first source");
    let second_id = write
        .registry_mut()
        .register_authored_source("assets/second.bin", "TestAsset")
        .expect("second source");
    let first = publish_record(&mut write, &active, "assets/first.bin", first_id, b"first");
    let second = publish_record(
        &mut write,
        &active,
        "assets/second.bin",
        second_id,
        b"second",
    );
    assert_ne!(first, second);
    write.commit().expect("generation");
    assert_eq!(object_count(project.path()), 2);
}

#[test]
fn concurrent_same_digest_savepoints_dedupe_without_sharing_coordinator_copies() {
    use alloc::sync::Arc;
    use std::sync::Barrier;

    let project = tempfile::tempdir().expect("project");
    let write = ProjectImportStore::begin_write(project.path()).expect("write");
    let bytes = vec![0x5a; 8 * 1024 * 1024];

    let first_savepoint = write.begin_savepoint().expect("first savepoint");
    let first_path = first_savepoint.output_dir().join("first.bin");
    std::fs::write(&first_path, &bytes).expect("first staged output");
    let first = first_savepoint
        .prepare(&[first_path])
        .expect("first prepare");
    let digest = first
        .outputs()
        .next()
        .expect("first output")
        .object_sha256()
        .clone();

    let second_savepoint = write.begin_savepoint().expect("second savepoint");
    let second_path = second_savepoint.output_dir().join("second.bin");
    std::fs::write(&second_path, &bytes).expect("second staged output");
    let second = second_savepoint
        .prepare(&[second_path])
        .expect("second prepare");
    assert_eq!(
        second
            .outputs()
            .next()
            .expect("second output")
            .object_sha256(),
        &digest
    );

    let start = Arc::new(Barrier::new(3));
    let (first_result, second_result) = std::thread::scope(|scope| {
        let first_start = Arc::clone(&start);
        let writer = &write;
        let first_thread = scope.spawn(move || {
            first_start.wait();
            writer.publish_savepoint(first)
        });
        let second_start = Arc::clone(&start);
        let writer = &write;
        let second_thread = scope.spawn(move || {
            second_start.wait();
            writer.publish_savepoint(second)
        });
        start.wait();
        (
            first_thread.join().expect("first publisher"),
            second_thread.join().expect("second publisher"),
        )
    });
    first_result.expect("first publication");
    second_result.expect("second publication");

    assert_eq!(
        std::fs::read(write.object_path(&digest)).expect("object bytes"),
        bytes
    );
    assert_eq!(object_count(project.path()), 1);
    let coordinator_copies = project
        .path()
        .join("caches/imports/staging")
        .join(write.transaction_id())
        .join("objects");
    assert_eq!(
        std::fs::read_dir(coordinator_copies)
            .expect("coordinator copy directory")
            .count(),
        0
    );
}

#[test]
fn stale_output_does_not_hide_a_later_structural_error() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("write");
    let missing_digest = publish_bytes(&write, "missing.bin", b"missing");
    let structural_digest = publish_bytes(&write, "structural.bin", b"structural");
    let primary_id = AssetId::new();
    let subasset_id = AssetId::subasset(primary_id, "structural");
    let (primary_digest, subasset_digest) = if primary_id.uuid() < subasset_id.uuid() {
        (missing_digest.clone(), structural_digest.clone())
    } else {
        (structural_digest.clone(), missing_digest.clone())
    };
    write
        .manifest_mut(&active)
        .upsert(ImportRecord {
            action: action("assets/multiple.bin", primary_id, &active, b"multiple"),
            outputs: vec![
                ManifestOutput {
                    asset_id: primary_id,
                    subasset: None,
                    type_name: "TestAsset".to_owned(),
                    object_sha256: primary_digest,
                    dependencies: Vec::new(),
                },
                ManifestOutput {
                    asset_id: subasset_id,
                    subasset: Some("structural".to_owned()),
                    type_name: "TestAsset".to_owned(),
                    object_sha256: subasset_digest,
                    dependencies: Vec::new(),
                },
            ],
        })
        .expect("manifest record");
    let store = write.commit().expect("generation");
    let next_write = ProjectImportStore::begin_write(project.path()).expect("next write");

    std::fs::remove_file(store.object_path(&missing_digest)).expect("remove first object");
    let structural_path = store.object_path(&structural_digest);
    std::fs::remove_file(&structural_path).expect("remove second object");
    std::fs::create_dir(&structural_path).expect("structural collision");

    let store_record = store
        .manifest(&active)
        .expect("store manifest")
        .get(&AssetKey::project("assets/multiple.bin").unwrap())
        .expect("store record");
    assert!(store.record_outputs_are_valid(store_record).is_err());
    let write_record = next_write
        .manifest(&active)
        .expect("writer manifest")
        .get(&AssetKey::project("assets/multiple.bin").unwrap())
        .expect("writer record");
    assert!(next_write.record_outputs_are_valid(write_record).is_err());
}

#[test]
fn corrupt_existing_object_is_atomically_replaced_by_verified_bytes() {
    use std::io::Read;
    let project = tempfile::tempdir().expect("project");
    let write = ProjectImportStore::begin_write(project.path()).expect("write");
    let savepoint = write.begin_savepoint().expect("savepoint");
    let staged = savepoint.output_dir().join("output.bin");
    std::fs::write(&staged, b"expected").expect("staged output");
    let prepared = savepoint.prepare(&[staged]).expect("prepare");
    let digest = prepared
        .outputs()
        .next()
        .expect("output")
        .object_sha256()
        .clone();
    let destination = write.object_path(&digest);
    std::fs::create_dir_all(destination.parent().expect("prefix")).expect("prefix");
    std::fs::write(&destination, b"collision").expect("collision");
    let mut old_reader = std::fs::File::open(&destination).expect("existing reader");

    write
        .publish_savepoint(prepared)
        .expect("repair corrupt object");
    assert_eq!(
        std::fs::read(&destination).expect("repaired bytes"),
        b"expected"
    );
    assert_eq!(crate::hash_file(&destination).unwrap(), digest);
    let mut previous = Vec::new();
    old_reader.read_to_end(&mut previous).unwrap();
    assert_eq!(
        previous, b"collision",
        "repair replaces the entry rather than modifying readers' bytes"
    );
}

#[test]
fn staged_source_change_after_prepare_is_rejected() {
    let project = tempfile::tempdir().expect("project");
    let write = ProjectImportStore::begin_write(project.path()).expect("write");
    let savepoint = write.begin_savepoint().expect("savepoint");
    let staged = savepoint.output_dir().join("output.bin");
    std::fs::write(&staged, b"before").expect("staged output");
    let prepared = savepoint
        .prepare(core::slice::from_ref(&staged))
        .expect("prepare");
    let digest = prepared
        .outputs()
        .next()
        .expect("output")
        .object_sha256()
        .clone();
    std::fs::write(staged, b"after").expect("mutate source");

    assert!(write.publish_savepoint(prepared).is_err());
    assert!(!write.object_path(&digest).exists());
}

#[cfg(unix)]
#[test]
fn published_object_does_not_share_the_importer_staged_inode() {
    use std::fs::OpenOptions;
    use std::io::{Seek, SeekFrom, Write};
    use std::os::unix::fs::MetadataExt;

    let project = tempfile::tempdir().expect("project");
    let write = ProjectImportStore::begin_write(project.path()).expect("write");
    let savepoint = write.begin_savepoint().expect("savepoint");
    let staged = savepoint.output_dir().join("output.bin");
    let mut retained = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&staged)
        .expect("retained staged handle");
    retained.write_all(b"immutable").expect("staged bytes");
    retained.sync_all().expect("sync staged");
    let staged_inode = retained.metadata().expect("staged metadata").ino();
    let staged_after_publish = staged.clone();
    let prepared = savepoint.prepare(&[staged]).expect("prepare");
    let digest = prepared
        .outputs()
        .next()
        .expect("output")
        .object_sha256()
        .clone();
    write.publish_savepoint(prepared).expect("publish");
    assert!(!staged_after_publish.exists());
    let object = write.object_path(&digest);
    assert_ne!(
        staged_inode,
        std::fs::metadata(&object).expect("object metadata").ino()
    );

    retained.set_len(0).expect("truncate retained inode");
    retained
        .seek(SeekFrom::Start(0))
        .expect("seek retained inode");
    retained
        .write_all(b"mutated")
        .expect("mutate retained inode");
    retained.sync_all().expect("sync mutation");
    assert_eq!(std::fs::read(&object).expect("object bytes"), b"immutable");
    assert_eq!(crate::hash_file(&object).expect("object digest"), digest);
}

#[cfg(unix)]
#[test]
fn symlink_collision_fails_without_touching_its_target() {
    let project = tempfile::tempdir().expect("project");
    let write = ProjectImportStore::begin_write(project.path()).expect("write");
    let savepoint = write.begin_savepoint().expect("savepoint");
    let staged = savepoint.output_dir().join("output.bin");
    std::fs::write(&staged, b"expected").expect("staged output");
    let prepared = savepoint.prepare(&[staged]).expect("prepare");
    let digest = prepared
        .outputs()
        .next()
        .expect("output")
        .object_sha256()
        .clone();
    let destination = write.object_path(&digest);
    std::fs::create_dir_all(destination.parent().expect("prefix")).expect("prefix");
    let outside = tempfile::NamedTempFile::new().expect("outside");
    std::fs::write(outside.path(), b"outside").expect("outside bytes");
    std::os::unix::fs::symlink(outside.path(), &destination).expect("symlink");

    assert!(write.publish_savepoint(prepared).is_err());
    assert_eq!(
        std::fs::read(outside.path()).expect("outside remains"),
        b"outside"
    );
    assert!(
        std::fs::symlink_metadata(destination)
            .expect("symlink remains")
            .file_type()
            .is_symlink()
    );
}

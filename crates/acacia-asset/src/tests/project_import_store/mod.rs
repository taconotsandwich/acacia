use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use acacia_core::AssetId;

use super::layout::StoreLayout;
use super::process_gate::{wait_for_waiter, WaiterKind};
use super::schema::{GenerationFile, HeadFile};
use super::transaction::ProjectImportCommitFault;
use super::*;
use crate::{
    hash_bytes, AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportRole,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput, Sha256Digest,
};

fn target(platform: &str) -> ImportTarget {
    ImportTarget::standard(platform, ImportRole::Client).expect("test target")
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

fn add_output(
    write: &mut ProjectImportWrite,
    target: &ImportTarget,
    source_path: &str,
    asset_id: AssetId,
    bytes: &[u8],
) -> Sha256Digest {
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let staged = savepoint.output_dir().join(format!("{asset_id}.bin"));
    std::fs::write(&staged, bytes).expect("write staged output");
    let prepared = savepoint
        .prepare(std::slice::from_ref(&staged))
        .expect("prepare savepoint");
    let prepared_output = prepared.outputs().next().expect("prepared output");
    let object_sha256 = prepared_output.object_sha256().to_owned();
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
        .expect("upsert manifest record");
    write
        .publish_savepoint(prepared)
        .expect("publish savepoint");
    object_sha256
}

fn first_output_path(store: &ProjectImportStore, target: &ImportTarget) -> PathBuf {
    let output = store
        .manifest(target)
        .expect("target manifest")
        .all_records()
        .next()
        .expect("manifest record")
        .outputs
        .first()
        .expect("manifest output");
    store.object_path(&output.object_sha256)
}

fn store_tree(project: &std::path::Path) -> Vec<(String, Option<Vec<u8>>)> {
    fn visit(
        root: &std::path::Path,
        directory: &std::path::Path,
        entries: &mut Vec<(String, Option<Vec<u8>>)>,
    ) {
        let mut children = std::fs::read_dir(directory)
            .expect("read store directory")
            .collect::<Result<Vec<_>, _>>()
            .expect("read store entries");
        children.sort_by_key(std::fs::DirEntry::file_name);
        for child in children {
            let path = child.path();
            let relative = path
                .strip_prefix(root)
                .expect("store-relative path")
                .to_string_lossy()
                .replace('\\', "/");
            if child.file_type().expect("entry type").is_dir() {
                entries.push((relative, None));
                visit(root, &path, entries);
            } else {
                entries.push((
                    relative,
                    Some(std::fs::read(path).expect("read store file")),
                ));
            }
        }
    }

    let root = ProjectImportStore::open(project)
        .expect("open store")
        .root()
        .to_path_buf();
    let mut entries = Vec::new();
    visit(&root, &root, &mut entries);
    entries
}

#[test]
fn fresh_store_and_first_generation_round_trip() {
    let project = tempfile::tempdir().expect("project");
    let fresh = ProjectImportStore::open(project.path()).expect("open fresh store");
    assert!(fresh.generation_sha256().is_none());
    assert!(fresh.registry().all_entries().is_empty());
    assert_eq!(fresh.head_path(), fresh.root().join("assets.registry"));

    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
    let asset_id = write
        .registry_mut()
        .register_authored_source("assets/data/item.bin", "TestAsset")
        .expect("register source");
    add_output(
        &mut write,
        &active,
        "assets/data/item.bin",
        asset_id,
        b"payload",
    );
    let committed = write.commit().expect("commit generation");
    assert_eq!(
        committed.read_output(&active, asset_id).expect("read"),
        Some(b"payload".to_vec())
    );

    let reopened = ProjectImportStore::open(project.path()).expect("reopen");
    assert_eq!(reopened.generation_sha256(), committed.generation_sha256());
    assert_eq!(
        reopened.read_output(&active, asset_id).expect("read"),
        Some(b"payload".to_vec())
    );
}

#[test]
fn store_ignores_os_metadata_regular_file() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
    let asset_id = write
        .registry_mut()
        .register_authored_source("assets/data/item.bin", "TestAsset")
        .expect("register source");
    add_output(
        &mut write,
        &active,
        "assets/data/item.bin",
        asset_id,
        b"payload",
    );
    let committed = write.commit().expect("commit generation");
    let before = committed
        .read_output(&active, asset_id)
        .expect("read before");
    std::fs::write(committed.root().join(".DS_Store"), b"finder metadata")
        .expect("write metadata file");

    let reopened = ProjectImportStore::open(project.path()).expect("reopen with metadata file");
    assert_eq!(
        reopened.read_output(&active, asset_id).expect("read after"),
        before
    );
}

#[test]
fn store_rejects_os_metadata_directory() {
    let project = tempfile::tempdir().expect("project");
    let store = ProjectImportStore::begin_write(project.path())
        .expect("begin write")
        .commit()
        .expect("commit generation");
    std::fs::create_dir(store.root().join(".DS_Store")).expect("create metadata directory");

    let error = ProjectImportStore::open(project.path())
        .err()
        .expect("reject metadata directory");
    assert!(error
        .to_string()
        .contains("unknown project import store entry"));
}

#[test]
fn immutable_open_validates_store_without_creating_writer_lock() {
    let project = tempfile::tempdir().expect("project");
    let committed = ProjectImportStore::begin_write(project.path())
        .expect("begin")
        .commit()
        .expect("commit");
    let expected_generation = committed
        .generation_sha256()
        .expect("generation")
        .to_owned();
    let lock = project.path().join(".acacia/imports/.writer.lock");
    std::fs::remove_file(&lock).expect("remove writer lock");

    let opened = ProjectImportStore::open_immutable(project.path()).expect("open immutable");

    assert_eq!(opened.generation_sha256(), Some(&expected_generation));
    assert!(!lock.exists(), "immutable open must not create {lock:?}");
}

#[test]
fn unchanged_state_reuses_deterministic_generation_digest() {
    let project = tempfile::tempdir().expect("project");
    let first = ProjectImportStore::begin_write(project.path())
        .expect("begin")
        .commit()
        .expect("commit");
    let digest = first
        .generation_sha256()
        .expect("generation digest")
        .to_owned();
    let second = ProjectImportStore::begin_write(project.path())
        .expect("begin")
        .commit()
        .expect("idempotent commit");
    assert_eq!(second.generation_sha256(), Some(&digest));
}

#[test]
fn target_update_preserves_other_manifest_and_registry_only_changes() {
    let project = tempfile::tempdir().expect("project");
    let linux = target("linux");
    let android = target("android");
    let mut first = ProjectImportStore::begin_write(project.path()).expect("begin");
    let linux_id = first
        .registry_mut()
        .register_authored_source("assets/linux.bin", "TestAsset")
        .expect("linux source");
    add_output(&mut first, &linux, "assets/linux.bin", linux_id, b"linux");
    first.commit().expect("first commit");

    let mut second = ProjectImportStore::begin_write(project.path()).expect("begin");
    let android_id = second
        .registry_mut()
        .register_authored_source("assets/android.bin", "TestAsset")
        .expect("android source");
    add_output(
        &mut second,
        &android,
        "assets/android.bin",
        android_id,
        b"android",
    );
    second.commit().expect("second commit");

    let mut registry_only = ProjectImportStore::begin_write(project.path()).expect("begin");
    registry_only
        .registry_mut()
        .register_authored_source("assets/metadata.bin", "Metadata")
        .expect("registry-only source");
    let store = registry_only.commit().expect("registry-only commit");
    assert_eq!(
        store.read_output(&linux, linux_id).expect("linux"),
        Some(b"linux".to_vec())
    );
    assert_eq!(
        store.read_output(&android, android_id).expect("android"),
        Some(b"android".to_vec())
    );
}

#[test]
fn a_second_writer_waits_until_the_current_writer_drops() {
    let project = tempfile::tempdir().expect("project");
    let first = ProjectImportStore::begin_write(project.path()).expect("first writer");
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    let project_root = project.path().to_owned();
    let (result_tx, result_rx) = mpsc::channel();
    let contender = thread::spawn(move || {
        let result = ProjectImportStore::begin_write(project_root)
            .map(drop)
            .map_err(|error| error.to_string());
        result_tx.send(result).expect("send writer result");
    });

    wait_for_waiter(&layout.root, WaiterKind::Writer);
    drop(first);
    result_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("writer result")
        .expect("writer after release");
    contender.join().expect("writer thread");
}

#[test]
fn savepoint_prepare_rejects_duplicate_escape_and_nonregular_outputs() {
    let project = tempfile::tempdir().expect("project");
    let write = ProjectImportStore::begin_write(project.path()).expect("begin");

    let duplicate = write.begin_savepoint().expect("savepoint");
    let duplicate_path = duplicate.output_dir().join("same.bin");
    std::fs::write(&duplicate_path, b"same").expect("duplicate fixture");
    assert!(duplicate
        .prepare(&[duplicate_path.clone(), duplicate_path])
        .is_err());

    let escaped = write.begin_savepoint().expect("savepoint");
    let outside = project.path().join("outside.bin");
    std::fs::write(&outside, b"outside").expect("outside fixture");
    assert!(escaped.prepare(&[outside]).is_err());

    let nonregular = write.begin_savepoint().expect("savepoint");
    let directory = nonregular.output_dir().join("directory");
    std::fs::create_dir(&directory).expect("directory fixture");
    assert!(nonregular.prepare(&[directory]).is_err());
}

#[cfg(unix)]
#[test]
fn savepoint_prepare_rejects_backslash_and_symlink_outputs() {
    let project = tempfile::tempdir().expect("project");
    let write = ProjectImportStore::begin_write(project.path()).expect("begin");

    let backslash = write.begin_savepoint().expect("savepoint");
    let backslash_path = backslash.output_dir().join("bad\\name.bin");
    std::fs::write(&backslash_path, b"bad").expect("backslash fixture");
    assert!(backslash.prepare(&[backslash_path]).is_err());

    let linked = write.begin_savepoint().expect("savepoint");
    let outside = tempfile::NamedTempFile::new().expect("outside");
    let link = linked.output_dir().join("link.bin");
    std::os::unix::fs::symlink(outside.path(), &link).expect("symlink fixture");
    let Err(error) = linked.prepare(&[link]) else {
        panic!("accepted symlink output");
    };
    assert!(error.to_string().contains("is not a regular file"));
}

#[cfg(unix)]
#[test]
fn savepoint_prepare_rejects_symlinked_output_directory_before_reading() {
    let project = tempfile::tempdir().expect("project");
    let outside = tempfile::tempdir().expect("outside");
    let write = ProjectImportStore::begin_write(project.path()).expect("begin");
    let savepoint = write.begin_savepoint().expect("savepoint");
    let output_dir = savepoint.output_dir().to_owned();
    std::fs::remove_dir(&output_dir).expect("remove output directory");
    std::os::unix::fs::symlink(outside.path(), &output_dir).expect("symlink output directory");
    let staged = output_dir.join("outside.bin");
    std::fs::write(&staged, b"outside").expect("outside fixture");

    let Err(error) = savepoint.prepare(&[staged]) else {
        panic!("accepted symlinked output directory");
    };
    assert!(error.to_string().contains("is not a regular directory"));
    assert_eq!(
        std::fs::read(outside.path().join("outside.bin")).expect("outside remains"),
        b"outside"
    );
}

#[test]
fn prepared_savepoint_and_transaction_drop_remove_staging() {
    let project = tempfile::tempdir().expect("project");
    let write = ProjectImportStore::begin_write(project.path()).expect("begin");
    let transaction_root = project
        .path()
        .join(".acacia/imports/staging")
        .join(write.transaction_id());
    let savepoint = write.begin_savepoint().expect("savepoint");
    let savepoint_root = savepoint
        .output_dir()
        .parent()
        .expect("savepoint root")
        .to_path_buf();
    let staged = savepoint.output_dir().join("output.bin");
    std::fs::write(&staged, b"output").expect("staged fixture");
    let prepared = savepoint.prepare(&[staged]).expect("prepare");
    drop(prepared);
    assert!(!savepoint_root.exists());
    drop(write);
    assert!(!transaction_root.exists());
}

#[test]
fn abandoned_transaction_does_not_change_prior_head() {
    let project = tempfile::tempdir().expect("project");
    let baseline = ProjectImportStore::begin_write(project.path())
        .expect("begin")
        .commit()
        .expect("baseline");
    let baseline_sha = baseline
        .generation_sha256()
        .expect("baseline generation")
        .to_owned();
    let mut abandoned = ProjectImportStore::begin_write(project.path()).expect("begin");
    abandoned
        .registry_mut()
        .register_authored_source("assets/abandoned.bin", "TestAsset")
        .expect("mutate");
    drop(abandoned);
    let reopened = ProjectImportStore::open(project.path()).expect("reopen prior state");
    assert_eq!(reopened.generation_sha256(), Some(&baseline_sha));
    assert!(reopened
        .registry()
        .lookup_by_path("assets/abandoned.bin")
        .is_none());
}

#[test]
fn unreachable_generation_without_head_is_never_adopted() {
    let project = tempfile::tempdir().expect("project");
    let root = project.path().join(".acacia/imports");
    std::fs::create_dir_all(root.join("generations/unreachable")).expect("orphan generation");
    let store = ProjectImportStore::open(project.path()).expect("open fresh");
    assert!(store.generation_sha256().is_none());
}

#[test]
fn missing_or_tampered_regular_object_is_stale_but_store_opens() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    let id = write
        .registry_mut()
        .register_authored_source("assets/item.bin", "TestAsset")
        .expect("register");
    add_output(&mut write, &active, "assets/item.bin", id, b"original");
    let store = write.commit().expect("commit");
    let path = first_output_path(&store, &active);
    std::fs::write(&path, b"tampered").expect("tamper");

    let tampered = ProjectImportStore::open(project.path()).expect("open tampered store");
    let record = tampered
        .manifest(&active)
        .expect("manifest")
        .get(&AssetKey::project("assets/item.bin").unwrap())
        .expect("record");
    assert!(!tampered
        .record_outputs_are_valid(record)
        .expect("stale validation"));
    assert!(tampered.read_output(&active, id).is_err());

    std::fs::remove_file(path).expect("remove object");
    let missing = ProjectImportStore::open(project.path()).expect("open missing store");
    let record = missing
        .manifest(&active)
        .expect("manifest")
        .get(&AssetKey::project("assets/item.bin").unwrap())
        .expect("record");
    assert!(!missing
        .record_outputs_are_valid(record)
        .expect("missing validation"));
}

#[test]
fn corrupt_generation_member_and_dangling_head_fail_closed() {
    let project = tempfile::tempdir().expect("project");
    let store = ProjectImportStore::begin_write(project.path())
        .expect("begin")
        .commit()
        .expect("commit");
    let generation = store.generation_sha256().expect("generation");
    let registry = store
        .root()
        .join("generations")
        .join(generation.as_str())
        .join("registry.toml");
    std::fs::write(&registry, b"schema = 2\nassets = []\n\n").expect("corrupt registry bytes");
    assert!(ProjectImportStore::open(project.path()).is_err());

    let dangling = tempfile::tempdir().expect("dangling project");
    let root = dangling.path().join(".acacia/imports");
    std::fs::create_dir_all(root.join("generations")).expect("generations");
    let digest = Sha256Digest::parse(&"a".repeat(64)).expect("digest");
    std::fs::write(
        root.join("assets.registry"),
        HeadFile::new(digest).canonical_bytes().expect("HEAD"),
    )
    .expect("write HEAD");
    assert!(ProjectImportStore::open(dangling.path()).is_err());
}

#[test]
fn commit_rejects_missing_object_reference() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let output_id = AssetId::new();
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    write
        .manifest_mut(&active)
        .upsert(ImportRecord {
            action: action(
                "assets/invalid.bin",
                output_id,
                &active,
                b"invalid-reference",
            ),
            outputs: vec![ManifestOutput {
                asset_id: output_id,
                subasset: None,
                type_name: "TestAsset".to_owned(),
                object_sha256: hash_bytes(b"missing"),
                dependencies: Vec::new(),
            }],
        })
        .expect("manifest accepts object reference");
    assert!(write.commit().is_err());
    assert!(ProjectImportStore::open(project.path())
        .expect("failed commit leaves fresh store")
        .generation_sha256()
        .is_none());
}

#[test]
fn failure_after_generation_publication_restores_the_exact_store_tree() {
    let project = tempfile::tempdir().expect("project");
    let mut initial = ProjectImportStore::begin_write(project.path()).expect("initial write");
    initial
        .registry_mut()
        .register_authored_source("assets/first.bin", "TestAsset")
        .expect("register initial source");
    let base = initial.commit().expect("commit initial generation");
    let base_generation = base.generation_sha256().cloned();
    let base_tree = store_tree(project.path());

    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/second.bin", "TestAsset")
        .expect("register candidate source");
    let error =
        match candidate.commit_with_fault(ProjectImportCommitFault::AfterGenerationPublication) {
            Ok(_) => panic!("pre-HEAD fault must leave the candidate uncommitted"),
            Err(error) => error,
        };

    assert!(error
        .to_string()
        .contains("injected failure after generation publication"));
    let reopened = ProjectImportStore::open(project.path()).expect("reopen base generation");
    assert_eq!(reopened.generation_sha256(), base_generation.as_ref());
    assert!(reopened
        .registry()
        .lookup_by_path("assets/second.bin")
        .is_none());
    assert_eq!(store_tree(project.path()), base_tree);
}

#[test]
fn embedded_target_must_match_descriptor_key_and_manifest_filename() {
    let project = tempfile::tempdir().expect("project");
    let linux = target("linux");
    let android = target("android");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    write.manifest_mut(&linux);
    let store = write.commit().expect("commit");
    let old_sha = store.generation_sha256().expect("generation");
    let old_dir = store.root().join("generations").join(old_sha.as_str());
    let descriptor_source =
        std::fs::read_to_string(old_dir.join("generation.toml")).expect("descriptor");
    let mut descriptor = GenerationFile::parse(&descriptor_source).expect("parse descriptor");
    descriptor.manifests[0].target_key = android.cache_key();
    descriptor.manifests[0].target = android.clone();
    let descriptor_bytes = descriptor.canonical_bytes().expect("descriptor bytes");
    let new_sha = hash_bytes(&descriptor_bytes);
    let new_dir = store.root().join("generations").join(new_sha.as_str());
    std::fs::create_dir_all(new_dir.join("manifests")).expect("new generation");
    std::fs::write(new_dir.join("generation.toml"), descriptor_bytes).expect("descriptor");
    std::fs::copy(old_dir.join("registry.toml"), new_dir.join("registry.toml"))
        .expect("copy registry");
    std::fs::copy(
        old_dir
            .join("manifests")
            .join(format!("{}.toml", linux.cache_key())),
        new_dir
            .join("manifests")
            .join(format!("{}.toml", android.cache_key())),
    )
    .expect("copy manifest under mismatched key");
    std::fs::write(
        store.root().join("assets.registry"),
        HeadFile::new(new_sha).canonical_bytes().expect("HEAD"),
    )
    .expect("activate mismatch");
    assert!(ProjectImportStore::open(project.path()).is_err());
}

#[cfg(unix)]
#[test]
fn object_symlink_is_rejected_by_store_open() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    let id = write
        .registry_mut()
        .register_authored_source("assets/item.bin", "TestAsset")
        .expect("register");
    add_output(&mut write, &active, "assets/item.bin", id, b"inside");
    let store = write.commit().expect("commit");
    let object = first_output_path(&store, &active);
    let outside = tempfile::NamedTempFile::new().expect("outside");
    std::fs::remove_file(&object).expect("remove object");
    std::os::unix::fs::symlink(outside.path(), object).expect("symlink object");
    let record = store
        .manifest(&active)
        .expect("manifest")
        .get(&AssetKey::project("assets/item.bin").unwrap())
        .expect("record");
    assert!(store.output_path(&active, id).is_err());
    assert!(store.read_output(&active, id).is_err());
    assert!(store.record_outputs_are_valid(record).is_err());
    assert!(ProjectImportStore::open(project.path()).is_err());
}

#[cfg(unix)]
#[test]
fn controlled_dangling_symlink_is_not_treated_as_absent() {
    let project = tempfile::tempdir().expect("project");
    std::fs::create_dir_all(project.path().join(".acacia")).expect("metadata root");
    std::os::unix::fs::symlink(
        project.path().join("missing"),
        project.path().join(".acacia/imports"),
    )
    .expect("dangling store symlink");
    assert!(ProjectImportStore::open(project.path()).is_err());
}

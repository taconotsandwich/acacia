use core::time::Duration;
use std::sync::mpsc;
use std::thread;

use acacia_core::AssetId;

use super::layout::StoreLayout;
use super::process_gate::{WaiterKind, wait_for_waiter};
use super::*;
use crate::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportRole, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, Sha256Digest, hash_bytes,
};

pub(super) fn target(platform: &str) -> ImportTarget {
    ImportTarget::standard(platform, ImportRole::Client).expect("test target")
}

pub(super) fn action(
    source_path: &str,
    asset_id: AssetId,
    target: &ImportTarget,
    bytes: &[u8],
) -> ImportActionIdentity {
    ImportActionIdentity::new(
        ImportPrimaryInput::new(asset_id, AssetKey::project(source_path).unwrap(), hash_bytes(bytes)).unwrap(),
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

pub(super) fn add_output(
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
        .prepare(core::slice::from_ref(&staged))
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
                references: Vec::new(),
            }],
        })
        .expect("upsert manifest record");
    write.publish_savepoint(prepared).expect("publish savepoint");
    object_sha256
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
    add_output(&mut write, &active, "assets/data/item.bin", asset_id, b"payload");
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
    add_output(&mut write, &active, "assets/data/item.bin", asset_id, b"payload");
    let committed = write.commit().expect("commit generation");
    let before = committed.read_output(&active, asset_id).expect("read before");
    std::fs::write(committed.root().join(".DS_Store"), b"finder metadata").expect("write metadata file");

    let reopened = ProjectImportStore::open(project.path()).expect("reopen with metadata file");
    assert_eq!(reopened.read_output(&active, asset_id).expect("read after"), before);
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
    assert!(error.to_string().contains("unknown project import store entry"));
}

#[test]
fn immutable_open_validates_store_without_creating_writer_lock() {
    let project = tempfile::tempdir().expect("project");
    let committed = ProjectImportStore::begin_write(project.path())
        .expect("begin")
        .commit()
        .expect("commit");
    let expected_generation = committed.generation_sha256().expect("generation").to_owned();
    let lock = project.path().join("caches/imports/.writer.lock");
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
    let digest = first.generation_sha256().expect("generation digest").to_owned();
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
    add_output(&mut second, &android, "assets/android.bin", android_id, b"android");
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
    assert!(duplicate.prepare(&[duplicate_path.clone(), duplicate_path]).is_err());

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
        .join("caches/imports/staging")
        .join(write.transaction_id());
    let savepoint = write.begin_savepoint().expect("savepoint");
    let savepoint_root = savepoint.output_dir().parent().expect("savepoint root").to_path_buf();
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
    let baseline_sha = baseline.generation_sha256().expect("baseline generation").to_owned();
    let mut abandoned = ProjectImportStore::begin_write(project.path()).expect("begin");
    abandoned
        .registry_mut()
        .register_authored_source("assets/abandoned.bin", "TestAsset")
        .expect("mutate");
    drop(abandoned);
    let reopened = ProjectImportStore::open(project.path()).expect("reopen prior state");
    assert_eq!(reopened.generation_sha256(), Some(&baseline_sha));
    assert!(reopened.registry().lookup_by_path("assets/abandoned.bin").is_none());
}

#[test]
fn removing_source_records_preserves_unmaterialized_outputs_of_other_targets() {
    let project = tempfile::tempdir().unwrap();
    let linux = target("linux");
    let web = target("web");
    let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
    let deleted_path = "assets/deleted.bin";
    let survivor_path = "assets/survivor.bin";
    let deleted = write
        .registry_mut()
        .register_authored_source(deleted_path, "TestAsset")
        .unwrap();
    let survivor = write
        .registry_mut()
        .register_authored_source(survivor_path, "TestAsset")
        .unwrap();
    add_output(&mut write, &linux, deleted_path, deleted, b"linux deleted");
    add_output(&mut write, &web, deleted_path, deleted, b"web deleted");
    add_output(&mut write, &linux, survivor_path, survivor, b"linux survivor");
    let absent = add_output(&mut write, &web, survivor_path, survivor, b"web survivor");
    let baseline = write.commit().unwrap();
    std::fs::remove_file(baseline.object_path(&absent)).unwrap();

    let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
    write.remove_source_records(&AssetKey::project(deleted_path).unwrap());
    write.registry_mut().remove_source_or_subasset(deleted).unwrap();
    add_output(&mut write, &linux, survivor_path, survivor, b"linux survivor updated");
    let after = write
        .commit()
        .expect("removing records does not materialize an unrelated target");
    assert!(after.registry().lookup(deleted).is_none());
    for active in [&linux, &web] {
        assert!(after.manifest(active).unwrap().output(deleted).is_none());
        assert!(after.manifest(active).unwrap().output(survivor).is_some());
    }
    assert_eq!(
        after.read_output(&linux, survivor).unwrap(),
        Some(b"linux survivor updated".to_vec())
    );
    assert_eq!(
        after.manifest(&web).unwrap().output(survivor).unwrap().object_sha256,
        absent
    );
    assert!(!after.object_path(&absent).exists());
}

#[cfg(unix)]
#[test]
fn optional_metadata_reads_only_a_missing_path_as_absent() {
    use super::layout::optional_metadata;

    let project = tempfile::tempdir().expect("project");
    let file = project.path().join("file.bin");
    std::fs::write(&file, b"file").expect("file fixture");

    assert!(
        optional_metadata(&project.path().join("missing"))
            .expect("missing path")
            .is_none()
    );
    assert!(optional_metadata(&file).expect("present file").is_some());
    let Err(error) = optional_metadata(&file.join("child")) else {
        panic!("a path below a regular file read as absent or present");
    };
    assert!(
        matches!(&error, AssetRegistryError::IO(source) if source.kind() == std::io::ErrorKind::NotADirectory),
        "{error}"
    );
}

fn stage_blob(write: &ProjectImportWrite, file_name: &str, bytes: &[u8]) -> Sha256Digest {
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let staged = savepoint.output_dir().join(file_name);
    std::fs::write(&staged, bytes).expect("write staged blob");
    let prepared = savepoint
        .prepare(core::slice::from_ref(&staged))
        .expect("prepare blob savepoint");
    let digest = prepared
        .outputs()
        .next()
        .expect("prepared blob")
        .object_sha256()
        .clone();
    write.publish_savepoint(prepared).expect("publish blob savepoint");
    digest
}

#[test]
fn compiled_outputs_and_shader_library_stage_commit_and_read_through_store() {
    use crate::{CompiledArtifactRef, CompiledOutput, CompiledOutputState, CompiledShaderLibrary};

    let project = tempfile::tempdir().expect("project");
    let active = ImportTarget::editor();
    let other = target("linux");

    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
    let raw_id = write
        .registry_mut()
        .register_authored_source("assets/raw.bin", "TestAsset")
        .expect("register raw");
    let ready_id = write
        .registry_mut()
        .register_authored_source("assets/ready.wgsl", "acacia.shader.shader")
        .expect("register ready");
    let build_only_id = write
        .registry_mut()
        .register_authored_source("assets/include.wgsl", "acacia.shader.shader")
        .expect("register include");
    let failed_no_good_id = write
        .registry_mut()
        .register_authored_source("assets/broken.wgsl", "acacia.shader.shader")
        .expect("register broken");
    let failed_with_good_id = write
        .registry_mut()
        .register_authored_source("assets/material.acaciadata", "acacia.render.material_shader")
        .expect("register material");

    add_output(&mut write, &active, "assets/raw.bin", raw_id, b"raw-stage1");
    add_output(&mut write, &active, "assets/ready.wgsl", ready_id, b"wgsl-stage1");
    add_output(
        &mut write,
        &active,
        "assets/include.wgsl",
        build_only_id,
        b"include-stage1",
    );
    add_output(
        &mut write,
        &active,
        "assets/broken.wgsl",
        failed_no_good_id,
        b"broken-stage1",
    );
    add_output(
        &mut write,
        &active,
        "assets/material.acaciadata",
        failed_with_good_id,
        b"material-stage1",
    );

    let ready_compiled_sha = stage_blob(&write, "ready-compiled.bin", b"acsa-compiled");
    let last_good_sha = stage_blob(&write, "material-last-good.bin", b"material-last-good");
    let library_sha = stage_blob(&write, "project-shaders.acsl", b"acsl-library-bytes");

    write
        .manifest_mut(&active)
        .set_compiled_outputs(
            vec![
                CompiledOutput {
                    asset_id: ready_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: ready_compiled_sha.clone(),
                        dependencies: Vec::new(),
                        input_sha256: hash_bytes(b"wgsl-stage1"),
                    },
                },
                CompiledOutput {
                    asset_id: build_only_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::BuildOnly {
                        input_sha256: hash_bytes(b"include-stage1"),
                    },
                },
                CompiledOutput {
                    asset_id: failed_no_good_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/broken.wgsl".to_owned(),
                        message: "parse error".to_owned(),
                        input_sha256: hash_bytes(b"broken-stage1"),
                        last_good: None,
                    },
                },
                CompiledOutput {
                    asset_id: failed_with_good_id,
                    type_name: "acacia.render.material_shader".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/material.acaciadata".to_owned(),
                        message: "missing uniform".to_owned(),
                        input_sha256: hash_bytes(b"material-stage1"),
                        last_good: Some(CompiledArtifactRef {
                            object_sha256: last_good_sha.clone(),
                            dependencies: vec![ready_id],
                        }),
                    },
                },
            ],
            Some(CompiledShaderLibrary {
                object_sha256: library_sha.clone(),
                backends: vec!["metal".to_owned(), "wgpu".to_owned()],
                compilation_stamp: hash_bytes(b"stamp"),
            }),
        )
        .expect("set compiled outputs");
    write.commit().expect("commit compiled generation");

    let store = ProjectImportStore::open(project.path()).expect("reopen compiled store");
    assert_eq!(
        store.read_output(&active, raw_id).unwrap(),
        Some(b"raw-stage1".to_vec())
    );
    assert_eq!(
        store.read_output(&active, ready_id).unwrap(),
        Some(b"acsa-compiled".to_vec())
    );
    assert_eq!(store.read_output(&active, build_only_id).unwrap(), None);
    assert_eq!(store.read_output(&active, failed_no_good_id).unwrap(), None);
    assert_eq!(
        store.read_output(&active, failed_with_good_id).unwrap(),
        Some(b"material-last-good".to_vec())
    );

    assert_eq!(
        store.read_raw_output(&active, raw_id).unwrap(),
        Some(b"raw-stage1".to_vec())
    );
    assert_eq!(
        store.read_raw_output(&active, ready_id).unwrap(),
        Some(b"wgsl-stage1".to_vec())
    );
    assert_eq!(
        store.read_raw_output(&active, build_only_id).unwrap(),
        Some(b"include-stage1".to_vec())
    );
    assert_eq!(
        store.read_raw_output(&active, failed_no_good_id).unwrap(),
        Some(b"broken-stage1".to_vec())
    );
    assert_eq!(
        store.read_raw_output(&active, failed_with_good_id).unwrap(),
        Some(b"material-stage1".to_vec())
    );
    assert_eq!(store.read_raw_output(&other, raw_id).unwrap(), None);
    assert_eq!(store.read_raw_output(&active, AssetId::new()).unwrap(), None);

    assert_eq!(
        store.output_path(&active, ready_id).unwrap(),
        Some(store.object_path(&ready_compiled_sha))
    );
    assert_eq!(store.output_path(&active, build_only_id).unwrap(), None);
    assert_eq!(store.output_path(&active, failed_no_good_id).unwrap(), None);
    assert_eq!(
        store.output_path(&active, failed_with_good_id).unwrap(),
        Some(store.object_path(&last_good_sha))
    );

    assert_eq!(
        store.failed_load(&active, ready_id, "bad").map(|f| f.object_sha256),
        Some(ready_compiled_sha)
    );
    assert!(store.failed_load(&active, build_only_id, "bad").is_none());
    assert!(store.failed_load(&active, failed_no_good_id, "bad").is_none());
    assert_eq!(
        store
            .failed_load(&active, failed_with_good_id, "bad")
            .map(|f| f.object_sha256),
        Some(last_good_sha)
    );

    assert_eq!(
        store.read_shader_library(&active).unwrap(),
        Some(b"acsl-library-bytes".to_vec())
    );
    assert_eq!(store.read_shader_library(&other).unwrap(), None);

    let library_path = store.object_path(&library_sha);
    std::fs::write(&library_path, b"corrupt-library-bytes").expect("corrupt shader library");
    let error = store
        .read_shader_library(&active)
        .expect_err("corrupt shader library must be rejected");
    assert!(error.to_string().contains("SHA-256"), "{error}");

    std::fs::remove_file(&library_path).expect("remove shader library");
    assert!(store.read_shader_library(&active).is_err());

    let raw_ready_sha = store
        .manifest(&active)
        .unwrap()
        .output(ready_id)
        .unwrap()
        .object_sha256
        .clone();
    std::fs::write(store.object_path(&raw_ready_sha), b"corrupt-raw-stage1").expect("corrupt raw stage1");
    let raw_err = store
        .read_raw_output(&active, ready_id)
        .expect_err("corrupt Stage 1 object must be rejected");
    assert!(raw_err.to_string().contains("SHA-256"), "{raw_err}");
}

#[test]
fn manifest_without_compiled_fields_opens_cleanly_in_store() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
    let asset_id = write
        .registry_mut()
        .register_authored_source("assets/data/plain.bin", "TestAsset")
        .expect("register source");
    add_output(&mut write, &active, "assets/data/plain.bin", asset_id, b"plain");
    let committed = write.commit().expect("commit");
    let generation = committed.generation_sha256().expect("generation");
    let manifest_path = committed
        .root()
        .join("generations")
        .join(generation.as_str())
        .join("manifests")
        .join(format!("{}.toml", active.cache_key()));
    let manifest_toml = std::fs::read_to_string(&manifest_path).expect("manifest toml");
    assert!(manifest_toml.starts_with("schema = 0\n"));
    assert!(!manifest_toml.contains("compiled_outputs"));
    assert!(!manifest_toml.contains("shader_library"));

    let reopened = ProjectImportStore::open(project.path()).expect("open store without compiled fields");
    assert_eq!(reopened.generation_sha256(), Some(generation));
    assert_eq!(
        reopened.read_output(&active, asset_id).unwrap(),
        Some(b"plain".to_vec())
    );
    assert_eq!(
        reopened.read_raw_output(&active, asset_id).unwrap(),
        Some(b"plain".to_vec())
    );
    assert_eq!(reopened.read_shader_library(&active).unwrap(), None);
}

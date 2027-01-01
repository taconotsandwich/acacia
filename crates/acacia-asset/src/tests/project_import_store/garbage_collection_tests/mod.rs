use core::time::Duration;
use std::path::Path;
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

fn target(platform: &str) -> ImportTarget {
    ImportTarget::standard(platform, ImportRole::Client).expect("target")
}

fn action(source_path: &str, asset_id: AssetId, target: &ImportTarget, bytes: &[u8]) -> ImportActionIdentity {
    ImportActionIdentity::new(
        ImportPrimaryInput::new(
            asset_id,
            AssetKey::project(source_path).expect("source key"),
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

fn publish_bytes(write: &ProjectImportWrite, file_name: &str, bytes: &[u8]) -> Sha256Digest {
    let savepoint = write.begin_savepoint().expect("savepoint");
    let staged = savepoint.output_dir().join(file_name);
    std::fs::write(&staged, bytes).expect("staged output");
    let prepared = savepoint.prepare(&[staged]).expect("prepare");
    let digest = prepared
        .outputs()
        .next()
        .expect("prepared output")
        .object_sha256()
        .clone();
    write.publish_savepoint(prepared).expect("publish");
    digest
}

fn add_output(
    write: &mut ProjectImportWrite,
    target: &ImportTarget,
    source_path: &str,
    bytes: &[u8],
) -> (AssetId, AssetKey, Sha256Digest) {
    let asset_id = write
        .registry_mut()
        .register_authored_source(source_path, "TestAsset")
        .expect("register source");
    let digest = publish_bytes(write, &format!("{asset_id}.bin"), bytes);
    let source_key = AssetKey::project(source_path).expect("source key");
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
                references: Vec::new(),
            }],
        })
        .expect("manifest record");
    (asset_id, source_key, digest)
}

fn assert_object_exists(write: &ProjectImportWrite, digest: &Sha256Digest) {
    assert!(
        write.object_path(digest).is_file(),
        "expected object {digest} to survive"
    );
}

fn generation_count(project: &Path) -> usize {
    std::fs::read_dir(project.join("caches/imports/generations"))
        .expect("generation directory")
        .count()
}

fn publish_orphans(project: &Path, objects: &[(&str, &[u8])]) -> Vec<(Sha256Digest, std::path::PathBuf)> {
    let publisher = ProjectImportStore::begin_write(project).expect("orphan publisher");
    let published = objects
        .iter()
        .map(|(name, bytes)| {
            let digest = publish_bytes(&publisher, name, bytes);
            let path = publisher.object_path(&digest);
            (digest, path)
        })
        .collect();
    drop(publisher);
    published
}

#[test]
fn collector_keeps_every_generation_target_and_removes_only_orphans() {
    let project = tempfile::tempdir().expect("project");
    let linux = target("linux");
    let android = target("android");
    let windows = target("windows");
    let macos = target("macos");

    let mut first = ProjectImportStore::begin_write(project.path()).expect("first writer");
    let (linux_id, linux_key, linux_digest) = add_output(&mut first, &linux, "assets/linux.bin", b"linux");
    let (android_id, android_key, android_digest) = add_output(&mut first, &android, "assets/android.bin", b"android");
    let first_store = first.commit().expect("first generation");
    let first_generation = first_store
        .generation_sha256()
        .expect("first generation digest")
        .clone();

    let mut second = ProjectImportStore::begin_write(project.path()).expect("second writer");
    second
        .manifest_mut(&linux)
        .remove_source(&linux_key)
        .expect("remove linux record");
    second
        .manifest_mut(&android)
        .remove_source(&android_key)
        .expect("remove android record");
    let (_, windows_key, windows_digest) = add_output(&mut second, &windows, "assets/windows.bin", b"windows");
    second.commit().expect("second generation");

    let mut third = ProjectImportStore::begin_write(project.path()).expect("third writer");
    third
        .manifest_mut(&windows)
        .remove_source(&windows_key)
        .expect("remove windows record");
    let (_, _, macos_digest) = add_output(&mut third, &macos, "assets/macos.bin", b"macos");
    let current_store = third.commit().expect("current generation");
    let tampered_reachable = current_store.object_path(&macos_digest);
    std::fs::write(&tampered_reachable, b"tampered reachable").expect("tamper reachable regular object");

    let mut orphans = publish_orphans(project.path(), &[("orphan.bin", b"orphan")]);
    let (orphan, orphan_path) = orphans.pop().expect("orphan");
    let mut collector = ProjectImportStore::begin_write(project.path()).expect("collector");
    assert_eq!(generation_count(project.path()), 3);

    assert_eq!(collector.collect_unreferenced_objects().expect("collect orphan"), 1);
    assert_eq!(collector.object_path(&orphan), orphan_path);
    assert!(!orphan_path.exists());
    for digest in [&linux_digest, &android_digest, &windows_digest, &macos_digest] {
        assert_object_exists(&collector, digest);
    }
    assert_eq!(
        std::fs::read(&tampered_reachable).expect("tampered reachable object survives"),
        b"tampered reachable"
    );
    assert_eq!(generation_count(project.path()), 3);
    assert_eq!(
        collector.collect_unreferenced_objects().expect("idempotent collection"),
        0
    );

    let retained_first = collector
        .open_generation(&first_generation)
        .expect("open retained first generation");
    assert_eq!(
        retained_first
            .read_output(&linux, linux_id)
            .expect("read retained linux output"),
        Some(b"linux".to_vec())
    );
    assert_eq!(
        retained_first
            .read_output(&android, android_id)
            .expect("read retained android output"),
        Some(b"android".to_vec())
    );
}

#[test]
fn collector_keeps_the_objects_of_a_record_its_transaction_removed() {
    let project = tempfile::tempdir().expect("project");
    let linux = target("linux");
    let mut first = ProjectImportStore::begin_write(project.path()).expect("first writer");
    let (_, key, digest) = add_output(&mut first, &linux, "assets/linux.bin", b"linux");
    first.commit().expect("first generation");

    let mut collector = ProjectImportStore::begin_write(project.path()).expect("collector");
    collector
        .manifest_mut(&linux)
        .remove_source(&key)
        .expect("remove linux record");

    assert_eq!(collector.collect_unreferenced_objects().expect("collect"), 0);
    assert_object_exists(&collector, &digest);
}

#[test]
fn malformed_retained_generation_prevents_any_object_deletion() {
    let project = tempfile::tempdir().expect("project");
    ProjectImportStore::begin_write(project.path())
        .expect("baseline writer")
        .commit()
        .expect("baseline generation");
    let orphans = publish_orphans(
        project.path(),
        &[
            ("first-orphan.bin", b"first orphan"),
            ("second-orphan.bin", b"second orphan"),
        ],
    );
    let mut collector = ProjectImportStore::begin_write(project.path()).expect("collector");
    let malformed_digest = Sha256Digest::parse(&"f".repeat(64)).expect("digest");
    std::fs::create_dir(
        project
            .path()
            .join("caches/imports/generations")
            .join(malformed_digest.as_str()),
    )
    .expect("malformed retained generation");

    assert!(collector.collect_unreferenced_objects().is_err());
    for (digest, _) in &orphans {
        assert_object_exists(&collector, digest);
    }
}

#[test]
fn malformed_object_layout_prevents_any_object_deletion() {
    let project = tempfile::tempdir().expect("project");
    let orphans = publish_orphans(
        project.path(),
        &[
            ("first-orphan.bin", b"first orphan"),
            ("second-orphan.bin", b"second orphan"),
        ],
    );
    let mut collector = ProjectImportStore::begin_write(project.path()).expect("collector");
    let misplaced_digest = hash_bytes(b"misplaced");
    let wrong_prefix = if misplaced_digest.as_str().starts_with("00") {
        "01"
    } else {
        "00"
    };
    let misplaced = project
        .path()
        .join("caches/imports/objects/sha256")
        .join(wrong_prefix)
        .join(misplaced_digest.as_str());
    std::fs::create_dir_all(misplaced.parent().expect("prefix")).expect("wrong prefix");
    std::fs::write(&misplaced, b"misplaced").expect("misplaced object");

    assert!(collector.collect_unreferenced_objects().is_err());
    for (digest, _) in &orphans {
        assert_object_exists(&collector, digest);
    }
    assert_eq!(
        std::fs::read(misplaced).expect("misplaced object remains"),
        b"misplaced"
    );
}

#[cfg(unix)]
#[test]
fn symlinked_digest_prefix_prevents_deletion_and_preserves_outside_bytes() {
    let project = tempfile::tempdir().expect("project");
    let orphans = publish_orphans(
        project.path(),
        &[
            ("first-orphan.bin", b"first orphan"),
            ("second-orphan.bin", b"second orphan"),
        ],
    );
    let linked_prefix = (0u16..=255)
        .map(|value| format!("{value:02x}"))
        .find(|prefix| orphans.iter().all(|(digest, _)| !digest.as_str().starts_with(prefix)))
        .expect("unused digest prefix");
    let outside = tempfile::tempdir().expect("outside");
    let outside_file = outside.path().join("outside.bin");
    std::fs::write(&outside_file, b"outside").expect("outside bytes");
    let prefix_link = project.path().join("caches/imports/objects/sha256").join(linked_prefix);
    std::os::unix::fs::symlink(outside.path(), &prefix_link).expect("prefix symlink");
    let mut collector = ProjectImportStore::begin_write(project.path()).expect("collector");

    assert!(collector.collect_unreferenced_objects().is_err());
    for (digest, path) in &orphans {
        assert_object_exists(&collector, digest);
        assert!(path.is_file());
    }
    assert_eq!(std::fs::read(&outside_file).expect("outside bytes remain"), b"outside");
    assert!(
        std::fs::symlink_metadata(prefix_link)
            .expect("prefix symlink remains")
            .file_type()
            .is_symlink()
    );
}

#[test]
fn second_collector_waits_until_the_writer_lease_is_released() {
    let project = tempfile::tempdir().expect("project");
    let mut orphans = publish_orphans(project.path(), &[("orphan.bin", b"orphan")]);
    let (_, orphan_path) = orphans.pop().expect("orphan");
    let first = ProjectImportStore::begin_write(project.path()).expect("first collector");
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    let project_root = project.path().to_owned();
    let (result_tx, result_rx) = mpsc::channel();
    let contender = thread::spawn(move || {
        result_tx
            .send(ProjectImportStore::begin_write(project_root))
            .expect("send second collector");
    });

    wait_for_waiter(&layout.root, WaiterKind::Writer);
    assert!(orphan_path.is_file());
    drop(first);
    let mut second = result_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("second collector result")
        .expect("second collector after release");
    contender.join().expect("second collector thread");
    assert_eq!(
        second
            .collect_unreferenced_objects()
            .expect("second collector succeeds"),
        1
    );
    assert!(!orphan_path.exists());
}

#[test]
fn collector_rejects_a_writer_after_object_publication_starts() {
    let project = tempfile::tempdir().expect("project");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("writer");
    let digest = publish_bytes(&write, "uncommitted.bin", b"uncommitted");
    let path = write.object_path(&digest);

    let error = write
        .collect_unreferenced_objects()
        .expect_err("publication phase must exclude collection");
    assert!(error.to_string().contains("after object publication has started"));
    assert_eq!(
        std::fs::read(path).expect("uncommitted object survives"),
        b"uncommitted"
    );
}

#[test]
fn collector_keeps_compiled_outputs_last_good_and_shader_library_and_sweeps_superseded() {
    use crate::{CompiledArtifactRef, CompiledOutput, CompiledOutputState, CompiledShaderLibrary};

    let project = tempfile::tempdir().expect("project");
    let active = target("linux");

    let mut first = ProjectImportStore::begin_write(project.path()).expect("first writer");
    let (ready_id, _, ready_raw) = add_output(&mut first, &active, "assets/ready.wgsl", b"raw-ready");
    let (regressed_id, _, regressed_raw) = add_output(&mut first, &active, "assets/regressed.wgsl", b"raw-regressed");
    let ready_v1 = publish_bytes(&first, "ready-v1.bin", b"compiled-ready-v1");
    let last_good_v1 = publish_bytes(&first, "last-good-v1.bin", b"compiled-last-good-v1");
    let library_v1 = publish_bytes(&first, "library-v1.acsl", b"compiled-library-v1");
    first
        .manifest_mut(&active)
        .set_compiled_outputs(
            vec![
                CompiledOutput {
                    asset_id: ready_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: ready_v1.clone(),
                        dependencies: Vec::new(),
                        input_sha256: ready_raw.clone(),
                    },
                },
                CompiledOutput {
                    asset_id: regressed_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/regressed.wgsl".to_owned(),
                        message: "error v1".to_owned(),
                        input_sha256: regressed_raw.clone(),
                        last_good: Some(CompiledArtifactRef {
                            object_sha256: last_good_v1.clone(),
                            dependencies: Vec::new(),
                        }),
                    },
                },
            ],
            Some(CompiledShaderLibrary {
                object_sha256: library_v1.clone(),
                backends: vec!["wgpu".to_owned()],
                compilation_stamp: hash_bytes(b"stamp-v1"),
            }),
        )
        .expect("set v1 compiled outputs");
    let first_store = first.commit().expect("commit v1");
    let first_generation = first_store.generation_sha256().expect("v1 generation").clone();

    let mut collector = ProjectImportStore::begin_write(project.path()).expect("v1 collector");
    assert_eq!(collector.collect_unreferenced_objects().expect("gc v1"), 0);
    for digest in [&ready_raw, &regressed_raw, &ready_v1, &last_good_v1, &library_v1] {
        assert_object_exists(&collector, digest);
    }
    drop(collector);

    let mut second = ProjectImportStore::begin_write(project.path()).expect("second writer");
    let ready_v2 = publish_bytes(&second, "ready-v2.bin", b"compiled-ready-v2");
    let last_good_v2 = publish_bytes(&second, "last-good-v2.bin", b"compiled-last-good-v2");
    let library_v2 = publish_bytes(&second, "library-v2.acsl", b"compiled-library-v2");
    second
        .manifest_mut(&active)
        .set_compiled_outputs(
            vec![
                CompiledOutput {
                    asset_id: ready_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: ready_v2.clone(),
                        dependencies: Vec::new(),
                        input_sha256: ready_raw.clone(),
                    },
                },
                CompiledOutput {
                    asset_id: regressed_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/regressed.wgsl".to_owned(),
                        message: "error v2".to_owned(),
                        input_sha256: regressed_raw.clone(),
                        last_good: Some(CompiledArtifactRef {
                            object_sha256: last_good_v2.clone(),
                            dependencies: Vec::new(),
                        }),
                    },
                },
            ],
            Some(CompiledShaderLibrary {
                object_sha256: library_v2.clone(),
                backends: vec!["wgpu".to_owned()],
                compilation_stamp: hash_bytes(b"stamp-v2"),
            }),
        )
        .expect("set v2 compiled outputs");
    second.commit().expect("commit v2");

    let orphans = publish_orphans(
        project.path(),
        &[
            ("orphan-compiled.bin", b"orphan-compiled"),
            ("orphan-library.acsl", b"orphan-library"),
        ],
    );
    let mut collector = ProjectImportStore::begin_write(project.path()).expect("retained collector");
    assert_eq!(collector.collect_unreferenced_objects().expect("sweep orphans"), 2);
    for (_, path) in &orphans {
        assert!(!path.exists());
    }
    for digest in [
        &ready_raw,
        &regressed_raw,
        &ready_v1,
        &last_good_v1,
        &library_v1,
        &ready_v2,
        &last_good_v2,
        &library_v2,
    ] {
        assert_object_exists(&collector, digest);
    }
    drop(collector);

    std::fs::remove_dir_all(
        project
            .path()
            .join("caches/imports/generations")
            .join(first_generation.as_str()),
    )
    .expect("retire superseded v1 generation");

    let mut collector = ProjectImportStore::begin_write(project.path()).expect("post-retire collector");
    assert_eq!(
        collector.collect_unreferenced_objects().expect("sweep superseded v1"),
        3
    );
    for swept in [&ready_v1, &last_good_v1, &library_v1] {
        assert!(!collector.object_path(swept).exists(), "expected {swept} to be swept");
    }
    for kept in [&ready_raw, &regressed_raw, &ready_v2, &last_good_v2, &library_v2] {
        assert_object_exists(&collector, kept);
    }
    drop(collector);

    let reopened = ProjectImportStore::open(project.path()).expect("reopen v2");
    assert_eq!(
        reopened.read_output(&active, ready_id).unwrap(),
        Some(b"compiled-ready-v2".to_vec())
    );
    assert_eq!(
        reopened.read_output(&active, regressed_id).unwrap(),
        Some(b"compiled-last-good-v2".to_vec())
    );
    assert_eq!(
        reopened.read_shader_library(&active).unwrap(),
        Some(b"compiled-library-v2".to_vec())
    );
}

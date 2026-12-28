use super::*;

use acacia_file_lock::{FileLock, TryLockError};
use std::fs::File;

#[path = "recovery_boundaries.rs"]
mod recovery_boundaries;

fn write_manifest(project: &Path, contents: &[u8]) {
    std::fs::write(project.join("test-project.acaprj"), contents).expect("write manifest");
}

fn commit_generation(project: &Path, source: &str) -> Sha256Digest {
    let mut write = ProjectImportStore::begin_write(project).expect("begin import write");
    write
        .registry_mut()
        .register_authored_source(source, "TestAsset")
        .expect("register source");
    write
        .commit()
        .expect("commit import generation")
        .generation_sha256()
        .expect("committed generation")
        .clone()
}

fn commit_generation_with_recovery_fence(project: &Path, source: &str) -> Sha256Digest {
    let mut fence = ProjectImportStore::acquire_write_fence(project).expect("acquire recovery fence");
    fence
        .authorize_pending_recovery()
        .expect("authorize deliberate recovery-state write");
    let mut write = fence.begin_write().expect("begin recovery-fenced write");
    write
        .registry_mut()
        .register_authored_source(source, "TestAsset")
        .expect("register recovery-fenced source");
    write
        .commit()
        .expect("commit recovery-fenced generation")
        .generation_sha256()
        .expect("committed recovery-fenced generation")
        .clone()
}

fn assert_pending_store_head(project: &Path, expected: &Sha256Digest) {
    assert!(matches!(
        ProjectImportStore::open(project),
        Err(acacia_asset::AssetRegistryError::ImportRecoveryPending { .. })
    ));
    let fence = ProjectImportStore::acquire_write_fence(project).expect("acquire inspection fence");
    assert!(fence.recovery_pending());
    assert_eq!(
        fence
            .open()
            .expect("inspect store through recovery fence")
            .generation_sha256(),
        Some(expected)
    );
}

fn record_and_commit_generation(
    refresh: &PackageManifestRefresh,
    _project: &Path,
    source: &str,
) -> (Sha256Digest, acacia_asset::ProjectImportCommitLease) {
    let mut write = refresh.begin_import_write().expect("begin fenced import write");
    write
        .registry_mut()
        .register_authored_source(source, "TestAsset")
        .expect("register source");
    let expected = write
        .candidate_generation_sha256()
        .expect("predict candidate generation");
    refresh
        .record_candidate_head(Some(&expected))
        .expect("record candidate HEAD before persistence");
    let (store, lease) = match write.commit_retaining_lease() {
        Ok(committed) => committed,
        Err(failure) => {
            let (error, _lease) = failure.into_error_and_lease();
            panic!("commit import generation with lease: {error}");
        }
    };
    assert_eq!(store.generation_sha256(), Some(&expected));
    (expected, lease)
}

fn begin_refresh(project: &Path, candidate_manifest: &[u8]) -> PackageManifestRefresh {
    PackageManifestRefresh::begin(project, |_| Ok(candidate_manifest.to_vec())).expect("begin")
}

pub(super) fn assert_writer_lease_is_held(project: &Path) -> File {
    let lock_path = project.join("caches/imports/.writer.lock");
    let probe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)
        .expect("open writer lock probe");
    match FileLock::try_lock(probe) {
        Err(TryLockError::WouldBlock(probe)) => probe,
        Err(TryLockError::IO(error)) => {
            panic!("writer lock probe failed: {error}")
        }
        Ok(_) => panic!("writer lock probe unexpectedly acquired the retained lease"),
    }
}

fn assert_writer_lease_is_released(probe: File) {
    match FileLock::try_lock(probe) {
        Ok(probe) => drop(probe),
        Err(TryLockError::WouldBlock(_)) => {
            panic!("writer lock remained held after recovery")
        }
        Err(TryLockError::IO(error)) => {
            panic!("writer lock release probe failed: {error}")
        }
    }
}

#[test]
fn pending_refresh_recovery_restores_manifest_and_original_head() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    let original_head = commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    assert_eq!(
        std::fs::read(refresh.journal_root.join(ORIGINAL_MANIFEST_FILE)).expect("backup"),
        original_manifest
    );
    refresh.publish_candidate().expect("publish candidate");
    let (candidate_head, import_lease) = record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    assert_ne!(candidate_head, original_head);
    drop(import_lease);
    drop(refresh);

    recover_interrupted_package_refresh(project.path()).expect("recover pending refresh");

    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("restored manifest"),
        original_manifest
    );
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("recovered store")
            .generation_sha256(),
        Some(&original_head)
    );
    assert!(!journal_directory(project.path()).exists());
}

#[test]
fn committed_refresh_recovery_keeps_candidate_manifest_and_head() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (candidate_head, import_lease) = record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    assert_eq!(
        refresh.mark_committed(Some(&candidate_head)).expect("mark committed"),
        None
    );
    assert_eq!(
        std::fs::read(refresh.journal_root.join(COMMITTED_FILE)).expect("commit marker"),
        COMMITTED_BYTES
    );
    assert!(!refresh.journal_root.join(COMMITTED_STAGING_FILE).exists());
    drop(import_lease);
    drop(refresh);

    recover_interrupted_package_refresh(project.path()).expect("recover committed refresh");

    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("candidate manifest"),
        candidate_manifest
    );
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("candidate store")
            .generation_sha256(),
        Some(&candidate_head)
    );
    assert!(!journal_directory(project.path()).exists());
}

#[test]
fn commit_marker_failure_rolls_back_both_persistent_heads() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    let original_head = commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (candidate_head, import_lease) = record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");

    assert!(refresh.mark_committed_with_fault(Some(&candidate_head)).is_err());
    let message = refresh
        .rollback_with_import_lease("commit marker failed", import_lease)
        .expect("rollback must complete");

    assert_eq!(message, "commit marker failed");
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("restored manifest"),
        original_manifest
    );
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("restored store")
            .generation_sha256(),
        Some(&original_head)
    );
}

#[test]
fn failed_rollback_retains_both_leases_until_retry_completes() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    let original_head = commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (candidate_head, import_lease) = record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    assert!(refresh.mark_committed_with_fault(Some(&candidate_head)).is_err());
    let pending = refresh
        .rollback_with_import_lease_after_head_fault("commit marker failed", import_lease)
        .expect_err("injected rollback fault must retain recovery");
    assert!(pending.message().contains("project import writes remain blocked"));
    let writer_probe = assert_writer_lease_is_held(project.path());
    assert_eq!(
        pending
            .refresh
            .write_fence
            .open()
            .expect("recovery-fenced restored store")
            .generation_sha256(),
        Some(&original_head)
    );
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("candidate manifest"),
        candidate_manifest
    );

    if let Err(pending) = pending.retry() {
        let message = pending.message();
        drop(pending);
        panic!("recovery retry failed: {message}");
    }
    assert_writer_lease_is_released(writer_probe);
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("restored store after retry")
            .generation_sha256(),
        Some(&original_head)
    );
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("restored manifest"),
        original_manifest
    );
    assert!(!journal_directory(project.path()).exists());
}

#[test]
fn failed_committed_retirement_blocks_writers_until_retry() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (candidate_head, import_lease) = record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    assert_eq!(
        refresh.mark_committed(Some(&candidate_head)).expect("mark committed"),
        None
    );
    let pending = match refresh.finish_with_import_lease_before_retirement_fault(import_lease) {
        Ok(_lease) => panic!("injected retirement fault must retain recovery"),
        Err(pending) => pending,
    };
    assert!(pending.message().contains("journal retirement remains pending"));

    let writer_probe = assert_writer_lease_is_held(project.path());

    if let Err(pending) = pending.retry() {
        let message = pending.message();
        drop(pending);
        panic!("committed cleanup retry failed: {message}");
    }
    assert_writer_lease_is_released(writer_probe);
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("candidate store after retry")
            .generation_sha256(),
        Some(&candidate_head)
    );
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("candidate manifest"),
        candidate_manifest
    );
    assert!(!journal_directory(project.path()).exists());
}

#[test]
fn recovery_fault_retains_journal_and_a_later_retry_completes() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    let original_head = commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (_candidate_head, import_lease) =
        record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    drop(import_lease);
    drop(refresh);

    assert!(recover_interrupted_with_fault(project.path(), RecoveryFault::RestoreHead).is_err());
    assert!(journal_directory(project.path()).is_dir());
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("candidate manifest"),
        candidate_manifest
    );

    recover_interrupted_package_refresh(project.path()).expect("retry recovery");
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("restored manifest"),
        original_manifest
    );
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("restored store")
            .generation_sha256(),
        Some(&original_head)
    );
}

#[test]
fn pending_recovery_refuses_to_overwrite_an_external_manifest_edit() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    let external_manifest = b"[project]\nversion = \"0.3.0\"\n";
    write_manifest(project.path(), original_manifest);
    commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    write_manifest(project.path(), external_manifest);
    drop(refresh);

    let error = recover_interrupted_package_refresh(project.path()).expect_err("external edit must fail closed");

    assert!(error.contains("edited outside"));
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("external manifest"),
        external_manifest
    );
    assert!(journal_directory(project.path()).is_dir());
}

#[test]
fn manifest_restore_fault_leaves_recovery_retriable_after_head_restore() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    let original_head = commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (_candidate_head, import_lease) =
        record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    drop(import_lease);
    drop(refresh);

    assert!(recover_interrupted_with_fault(project.path(), RecoveryFault::RestoreManifest).is_err());
    assert!(matches!(
        ProjectImportStore::open(project.path()),
        Err(acacia_asset::AssetRegistryError::ImportRecoveryPending { .. })
    ));
    let recovery_fence =
        ProjectImportStore::acquire_write_fence(project.path()).expect("inspect recovery-fenced store");
    assert_eq!(
        recovery_fence.open().expect("restored store").generation_sha256(),
        Some(&original_head)
    );
    drop(recovery_fence);
    assert!(journal_directory(project.path()).is_dir());

    recover_interrupted_package_refresh(project.path()).expect("retry recovery");
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("restored manifest"),
        original_manifest
    );
}

#[test]
fn live_project_fence_blocks_recovery_and_a_second_refresh() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    drop(refresh);
    let writer_lease = FileLock::try_lock(
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(project.path().join("caches/imports/.writer.lock"))
            .expect("open writer lock directly"),
    )
    .expect("hold writer lock directly");

    let recovery_error =
        recover_interrupted_package_refresh(project.path()).expect_err("live refresh must not be recovered");
    assert!(recovery_error.contains("active project fence"));
    let second_error =
        PackageManifestRefresh::begin(project.path(), |_| Ok(b"[project]\nversion = \"0.4.0\"\n".to_vec()))
            .err()
            .expect("second refresh must not start");
    assert!(second_error.contains("active project fence"));
    assert!(journal_directory(project.path()).is_dir());

    drop(writer_lease);
    recover_interrupted_package_refresh(project.path()).expect("recover after lease release");
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("restored manifest"),
        original_manifest
    );
}

#[test]
fn transform_and_journal_use_the_same_manifest_snapshot() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);

    let refresh = PackageManifestRefresh::begin(project.path(), |snapshot| {
        assert_eq!(snapshot, original_manifest);
        Ok(candidate_manifest.to_vec())
    })
    .expect("begin from one snapshot");

    assert_eq!(refresh.original_manifest, original_manifest);
    assert_eq!(
        std::fs::read(refresh.journal_root.join(ORIGINAL_MANIFEST_FILE)).expect("journaled original"),
        original_manifest
    );
    assert_eq!(
        std::fs::read(refresh.journal_root.join(CANDIDATE_MANIFEST_FILE)).expect("journaled candidate"),
        candidate_manifest
    );
}

#[test]
fn pending_recovery_refuses_to_rewind_a_later_import_head() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (_candidate_head, import_lease) =
        record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    drop(import_lease);
    drop(refresh);
    let later_head = commit_generation_with_recovery_fence(project.path(), "assets/later.bin");

    let error = recover_interrupted_package_refresh(project.path()).expect_err("later import HEAD must fail closed");

    assert!(error.contains("changed outside the pending package refresh"));
    assert_pending_store_head(project.path(), &later_head);
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("candidate manifest"),
        candidate_manifest
    );
    assert!(journal_directory(project.path()).is_dir());
}

#[test]
fn committed_recovery_fails_closed_on_an_unproven_later_import_head() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (candidate_head, import_lease) = record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    assert_eq!(
        refresh.mark_committed(Some(&candidate_head)).expect("mark committed"),
        None
    );
    drop(import_lease);
    drop(refresh);
    let later_head = commit_generation_with_recovery_fence(project.path(), "assets/later.bin");

    let error =
        recover_interrupted_package_refresh(project.path()).expect_err("unproven later import HEAD must fail closed");

    assert!(error.contains("changed after a committed package refresh"));
    assert_pending_store_head(project.path(), &later_head);
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("candidate manifest"),
        candidate_manifest
    );
    assert!(journal_directory(project.path()).is_dir());
}

#[test]
fn malformed_commit_marker_fails_closed() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    std::fs::write(refresh.journal_root.join(COMMITTED_FILE), b"partial").expect("write malformed marker");
    drop(refresh);

    let error = recover_interrupted_package_refresh(project.path()).expect_err("malformed marker must not be accepted");

    assert!(error.contains("commit marker is malformed"));
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("candidate manifest"),
        candidate_manifest
    );
    assert!(journal_directory(project.path()).is_dir());
}

#[test]
fn retired_tombstone_is_ignored_and_cleaned_after_a_crash() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n";
    write_manifest(project.path(), original_manifest);
    commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (candidate_head, import_lease) = record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    assert_eq!(
        refresh.mark_committed(Some(&candidate_head)).expect("mark committed"),
        None
    );
    let retired = acacia_paths::project_cache_dir(project.path()).join("package-refresh.retired.test");
    acacia_paths::durable_fs::rename(&refresh.journal_root, &retired).expect("atomically retire journal");
    drop(import_lease);
    drop(refresh);

    recover_interrupted_package_refresh(project.path()).expect("clean retired tombstone");

    assert!(!retired.exists());
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("candidate store")
            .generation_sha256(),
        Some(&candidate_head)
    );
    assert_eq!(
        std::fs::read(project.path().join("test-project.acaprj")).expect("candidate manifest"),
        candidate_manifest
    );
}

#[test]
fn pending_journal_refuses_project_rename_and_survives_manual_manifest_rename() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n";
    let candidate_manifest = b"[project]\nversion = \"0.2.0\"\n\n[engine.packages]\nenabled = []\n";
    write_manifest(project.path(), original_manifest);
    let original_head = commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (_candidate_head, import_lease) =
        record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    drop(import_lease);
    drop(refresh);

    // 1. CLI / launcher rename refuses while the real pending journal exists.
    let err = acacia_project::manifest::rename_project(project.path(), "renamed-game")
        .expect_err("rename must refuse while package refresh journal is pending");
    assert!(
        matches!(
            err,
            acacia_project::manifest::ManifestError::PendingPackageRefresh { .. }
        ),
        "expected PendingPackageRefresh, got {err:?}"
    );
    assert!(err.to_string().contains("open the project in the editor once"), "{err}");

    // 2. Renaming the manifest file by hand while the journal is pending does
    // not break recovery because recovery discovers the manifest via find_project_manifest.
    std::fs::rename(
        project.path().join("test-project.acaprj"),
        project.path().join("hand-renamed.acaprj"),
    )
    .expect("manual manifest rename");

    let outcome = recover_interrupted_package_refresh(project.path()).expect("recover after manual rename");
    assert_eq!(outcome, PackageRefreshRecoveryOutcome::RolledBack);
    assert_eq!(
        std::fs::read(project.path().join("hand-renamed.acaprj")).expect("restored manifest"),
        original_manifest
    );
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("recovered store")
            .generation_sha256(),
        Some(&original_head)
    );
    assert!(!journal_directory(project.path()).exists());

    // 3. Once recovered, renaming the project succeeds cleanly.
    let renamed =
        acacia_project::manifest::rename_project(project.path(), "final-name").expect("rename after recovery");
    assert_eq!(renamed.old_name, "hand-renamed");
    assert_eq!(renamed.new_name, "final-name");
    assert_eq!(renamed.save_name, "hand-renamed");
    assert!(project.path().join("final-name.acaprj").is_file());
}

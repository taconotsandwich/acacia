use core::time::Duration;
use std::sync::mpsc;
use std::thread;

use crate::project_import_store::layout::StoreLayout;
use crate::project_import_store::process_gate::{WaiterKind, wait_for_waiter};

use super::*;

#[test]
fn predicted_candidate_generation_matches_the_committed_generation() {
    let project = tempfile::tempdir().expect("project");
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/predicted.bin", "TestAsset")
        .expect("register candidate source");

    let predicted = candidate
        .candidate_generation_sha256()
        .expect("predict candidate generation");
    assert!(candidate.base_generation_sha256().is_none());
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    let project_root = project.path().to_owned();
    let (reader_tx, reader_rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        reader_tx
            .send(ProjectImportStore::open(project_root))
            .expect("send reader result");
    });
    wait_for_waiter(&layout.root, WaiterKind::Reader);

    let committed = candidate.commit().expect("commit predicted generation");
    let observed = reader_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("reader result")
        .expect("reader after commit");
    reader.join().expect("reader thread");

    assert_eq!(committed.generation_sha256(), Some(&predicted));
    assert_eq!(observed.generation_sha256(), Some(&predicted));
}

#[test]
fn ordinary_commit_restores_its_base_after_head_replacement_failure() {
    let project = tempfile::tempdir().expect("project");
    let initial = ProjectImportStore::begin_write(project.path())
        .expect("initial write")
        .commit()
        .expect("commit initial generation");
    let initial_generation = initial.generation_sha256().cloned();
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/indeterminate.bin", "TestAsset")
        .expect("register candidate source");
    let candidate_generation = candidate
        .candidate_generation_sha256()
        .expect("candidate generation");

    let error = match candidate.commit_with_fault(ProjectImportCommitFault::AfterHeadReplacement) {
        Ok(_) => panic!("post-HEAD fault must not report a durable commit"),
        Err(error) => error,
    };
    let reopened = ProjectImportStore::open(project.path()).expect("reopen restored generation");

    assert!(
        error
            .to_string()
            .contains("injected failure after project import HEAD replacement")
    );
    assert_eq!(reopened.generation_sha256(), initial_generation.as_ref());
    assert!(
        reopened
            .registry()
            .lookup_by_path("assets/indeterminate.bin")
            .is_none()
    );
    assert!(
        !StoreLayout::resolve(project.path())
            .expect("store layout")
            .generation(&candidate_generation)
            .exists(),
        "ordinary commit recovery must remove its newly published candidate generation"
    );
}

#[test]
fn ordinary_commit_reports_commit_and_base_recovery_failures() {
    let project = tempfile::tempdir().expect("project");
    let mut initial = ProjectImportStore::begin_write(project.path()).expect("initial write");
    initial
        .registry_mut()
        .register_authored_source("assets/original.bin", "TestAsset")
        .expect("register original source");
    let initial = initial.commit().expect("commit initial generation");
    let initial_generation = initial
        .generation_sha256()
        .expect("initial generation")
        .clone();
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate source");
    std::fs::remove_dir_all(candidate.layout.generation(&initial_generation))
        .expect("remove captured base generation");

    let error = match candidate.commit_with_fault(ProjectImportCommitFault::AfterHeadReplacement) {
        Ok(_) => panic!("post-HEAD fault with missing base must fail"),
        Err(error) => error,
    };
    let message = error.to_string();
    let reopened = ProjectImportStore::open(project.path()).expect("reopen visible candidate");

    assert!(message.contains("injected failure after project import HEAD replacement"));
    assert!(message.contains("failed to restore project import HEAD after commit failure"));
    assert!(message.contains(initial_generation.as_str()));
    assert!(
        reopened
            .registry()
            .lookup_by_path("assets/candidate.bin")
            .is_some()
    );
}

#[test]
fn ordinary_activation_restores_its_base_after_head_replacement_failure() {
    let project = tempfile::tempdir().expect("project");
    let mut initial = ProjectImportStore::begin_write(project.path()).expect("initial write");
    initial
        .registry_mut()
        .register_authored_source("assets/original.bin", "TestAsset")
        .expect("register original source");
    let initial = initial.commit().expect("commit initial generation");
    let initial_generation = initial
        .generation_sha256()
        .expect("initial generation")
        .clone();
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate source");
    let candidate = candidate.commit().expect("commit candidate generation");
    let candidate_generation = candidate
        .generation_sha256()
        .expect("candidate generation")
        .clone();
    ProjectImportStore::restore_head_for_recovery(project.path(), Some(&initial_generation))
        .expect("restore initial generation before activation");

    let activation = ProjectImportStore::begin_write(project.path()).expect("activation write");
    let error = match activation.activate_generation_with_fault(
        &initial_generation,
        &candidate_generation,
        &ImporterCatalog::empty(),
        ProjectImportCommitFault::AfterHeadReplacement,
    ) {
        Ok(_) => panic!("post-HEAD activation fault must fail"),
        Err(error) => error,
    };
    let reopened = ProjectImportStore::open(project.path()).expect("reopen restored generation");

    assert!(
        error
            .to_string()
            .contains("injected failure after project import HEAD replacement")
    );
    assert_eq!(
        reopened.generation_sha256(),
        Some(&initial_generation),
        "ordinary activation must restore its captured base before releasing the writer lease"
    );
    assert!(
        reopened
            .registry()
            .lookup_by_path("assets/candidate.bin")
            .is_none()
    );
}

#[test]
fn indeterminate_commit_retains_writer_lease_until_head_recovery() {
    let project = tempfile::tempdir().expect("project");
    let mut initial = ProjectImportStore::begin_write(project.path()).expect("initial write");
    initial
        .registry_mut()
        .register_authored_source("assets/original.bin", "TestAsset")
        .expect("register original source");
    let initial = initial.commit().expect("commit initial generation");
    let initial_generation = initial
        .generation_sha256()
        .expect("initial generation")
        .clone();
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/indeterminate.bin", "TestAsset")
        .expect("register candidate source");
    let failure = match candidate
        .commit_retaining_lease_with_fault(ProjectImportCommitFault::AfterHeadReplacement)
    {
        Ok(_) => panic!("post-HEAD fault must retain an indeterminate failure"),
        Err(failure) => failure,
    };
    let (error, lease) = failure.into_error_and_lease();
    assert!(
        error
            .to_string()
            .contains("injected failure after project import HEAD replacement")
    );
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    let project_root = project.path().to_owned();
    let (writer_tx, writer_rx) = mpsc::channel();
    let contender = thread::spawn(move || {
        writer_tx
            .send(ProjectImportStore::begin_write(project_root))
            .expect("send writer result");
    });
    wait_for_waiter(&layout.root, WaiterKind::Writer);

    let missing_generation =
        Sha256Digest::parse(&"0".repeat(64)).expect("canonical missing generation");
    let failed_recovery =
        match lease.restore_head_for_recovery_retaining_lease(Some(&missing_generation)) {
            Ok(_) => panic!("unknown recovery generation must fail"),
            Err(failure) => failure,
        };
    let (_recovery_error, lease) = failed_recovery.into_error_and_lease();

    let (recovered, lease) = lease
        .restore_head_for_recovery_retaining_lease(Some(&initial_generation))
        .unwrap_or_else(|_| panic!("restore original HEAD while retaining the lease"));
    assert_eq!(
        recovered.generation_sha256(),
        Some(&initial_generation),
        "lease recovery must not mistake the writer's original base for the current HEAD"
    );
    assert!(
        recovered
            .registry()
            .lookup_by_path("assets/indeterminate.bin")
            .is_none()
    );
    drop(lease);
    let second = writer_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("second writer result")
        .expect("second writer after recovery lease release");
    contender.join().expect("second writer thread");
    assert_eq!(second.base_generation_sha256(), Some(&initial_generation));
    drop(second);
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("reopen recovered store")
            .generation_sha256(),
        Some(&initial_generation)
    );
}

#[test]
fn rollback_removes_the_generation_published_by_its_commit_lease() {
    let project = tempfile::tempdir().expect("project");
    let initial = ProjectImportStore::begin_write(project.path())
        .expect("initial write")
        .commit()
        .expect("commit initial generation");
    let initial_generation = initial
        .generation_sha256()
        .expect("initial generation")
        .clone();
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate source");
    let candidate_generation = candidate
        .candidate_generation_sha256()
        .expect("candidate generation");
    let (_candidate, lease) = candidate
        .commit_retaining_lease()
        .unwrap_or_else(|_| panic!("commit candidate while retaining its lease"));
    assert!(
        lease
            .write
            .layout
            .generation(&candidate_generation)
            .is_dir()
    );

    let (restored, lease) = lease
        .rollback_published_generation_retaining_lease(Some(&initial_generation))
        .unwrap_or_else(|_| panic!("roll back candidate generation"));

    assert_eq!(
        restored.generation_sha256(),
        Some(&initial_generation),
        "rollback must restore the captured generation"
    );
    assert!(
        !lease
            .write
            .layout
            .generation(&candidate_generation)
            .exists(),
        "rollback must remove an immutable generation newly published by this lease"
    );
}

#[test]
fn rollback_preserves_a_preexisting_content_addressed_generation() {
    let project = tempfile::tempdir().expect("project");
    let initial = ProjectImportStore::begin_write(project.path())
        .expect("initial write")
        .commit()
        .expect("commit initial generation");
    let initial_generation = initial
        .generation_sha256()
        .expect("initial generation")
        .clone();
    let mut first_candidate =
        ProjectImportStore::begin_write(project.path()).expect("first candidate write");
    first_candidate
        .registry_mut()
        .register_authored_source("assets/shared.bin", "TestAsset")
        .expect("register shared candidate source");
    let first_candidate = first_candidate
        .commit()
        .expect("publish shared candidate generation");
    let candidate_generation = first_candidate
        .generation_sha256()
        .expect("candidate generation")
        .clone();
    ProjectImportStore::restore_head_for_recovery(project.path(), Some(&initial_generation))
        .expect("restore initial generation");

    let mut repeated_candidate =
        ProjectImportStore::begin_write(project.path()).expect("repeated candidate write");
    *repeated_candidate.registry_mut() = first_candidate.registry().clone();
    assert_eq!(
        repeated_candidate
            .candidate_generation_sha256()
            .expect("predict repeated candidate"),
        candidate_generation
    );
    let (_candidate, lease) = repeated_candidate
        .commit_retaining_lease()
        .unwrap_or_else(|_| panic!("activate preexisting candidate"));
    let (restored, lease) = lease
        .rollback_published_generation_retaining_lease(Some(&initial_generation))
        .unwrap_or_else(|_| panic!("roll back preexisting candidate"));

    assert_eq!(restored.generation_sha256(), Some(&initial_generation));
    assert!(
        lease
            .write
            .layout
            .generation(&candidate_generation)
            .is_dir(),
        "rollback must not remove a generation that this lease did not publish"
    );
    drop(lease);
    let restored_candidate =
        ProjectImportStore::restore_head_for_recovery(project.path(), Some(&candidate_generation))
            .expect("preexisting candidate remains loadable");
    assert!(
        restored_candidate
            .registry()
            .lookup_by_path("assets/shared.bin")
            .is_some()
    );
}

#[test]
fn failed_generation_cleanup_retains_the_writer_lease_for_retry() {
    let project = tempfile::tempdir().expect("project");
    let initial = ProjectImportStore::begin_write(project.path())
        .expect("initial write")
        .commit()
        .expect("commit initial generation");
    let initial_generation = initial
        .generation_sha256()
        .expect("initial generation")
        .clone();
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/retry.bin", "TestAsset")
        .expect("register candidate source");
    let candidate_generation = candidate
        .candidate_generation_sha256()
        .expect("candidate generation");
    let (_candidate, lease) = candidate
        .commit_retaining_lease()
        .unwrap_or_else(|_| panic!("commit candidate while retaining its lease"));
    lease.write.commit_fault.store(
        ProjectImportCommitFault::PublishedGenerationRemoval as u8,
        Ordering::Release,
    );

    let failure =
        match lease.rollback_published_generation_retaining_lease(Some(&initial_generation)) {
            Ok(_) => panic!("injected generation cleanup failure must remain pending"),
            Err(failure) => failure,
        };
    let (error, lease) = failure.into_error_and_lease();
    assert!(
        error
            .to_string()
            .contains("injected failure after rolled-back generation removal")
    );
    assert!(
        !lease
            .write
            .layout
            .generation(&candidate_generation)
            .exists(),
        "the retained lease must make parent-directory sync retriable after child removal"
    );
    assert_eq!(
        load_current(&lease.write.layout)
            .expect("HEAD restored before cleanup sync failure")
            .generation_sha256(),
        Some(&initial_generation)
    );
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    let project_root = project.path().to_owned();
    let (writer_tx, writer_rx) = mpsc::channel();
    let contender = thread::spawn(move || {
        writer_tx
            .send(ProjectImportStore::begin_write(project_root))
            .expect("send writer result");
    });
    wait_for_waiter(&layout.root, WaiterKind::Writer);

    let (restored, lease) = lease
        .rollback_published_generation_retaining_lease(Some(&initial_generation))
        .unwrap_or_else(|_| panic!("retry rolled-back generation cleanup"));
    assert_eq!(restored.generation_sha256(), Some(&initial_generation));
    assert!(
        !lease
            .write
            .layout
            .generation(&candidate_generation)
            .exists()
    );
    drop(lease);
    let next_write = writer_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("next writer result")
        .expect("writer after cleanup retry");
    contender.join().expect("next writer thread");
    assert_eq!(
        next_write.base_generation_sha256(),
        Some(&initial_generation)
    );
}

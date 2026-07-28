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
    assert!(
        matches!(
            ProjectImportStore::open(project.path()),
            Err(AssetRegistryError::ImportWriteFenceBusy { .. })
        ),
        "ordinary readers must not observe a writer's unpublished candidate"
    );
    let committed = candidate.commit().expect("commit predicted generation");

    assert_eq!(committed.generation_sha256(), Some(&predicted));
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

    let error = match candidate.commit_with_fault(ProjectImportCommitFault::AfterHeadReplacement) {
        Ok(_) => panic!("post-HEAD fault must not report a durable commit"),
        Err(error) => error,
    };
    let reopened = ProjectImportStore::open(project.path()).expect("reopen restored generation");

    assert!(error
        .to_string()
        .contains("injected failure after project import HEAD replacement"));
    assert_eq!(reopened.generation_sha256(), initial_generation.as_ref());
    assert!(reopened
        .registry()
        .lookup_by_path("assets/indeterminate.bin")
        .is_none());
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
    assert!(reopened
        .registry()
        .lookup_by_path("assets/candidate.bin")
        .is_some());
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

    assert!(error
        .to_string()
        .contains("injected failure after project import HEAD replacement"));
    assert_eq!(
        reopened.generation_sha256(),
        Some(&initial_generation),
        "ordinary activation must restore its captured base before releasing the writer lease"
    );
    assert!(reopened
        .registry()
        .lookup_by_path("assets/candidate.bin")
        .is_none());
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
    assert!(error
        .to_string()
        .contains("injected failure after project import HEAD replacement"));
    assert!(matches!(
        ProjectImportStore::open(project.path()),
        Err(AssetRegistryError::ImportWriteFenceBusy { .. })
    ));
    assert!(matches!(
        ProjectImportStore::begin_write(project.path()),
        Err(AssetRegistryError::ImportWriteFenceBusy { .. })
    ));

    let missing_generation =
        Sha256Digest::parse(&"0".repeat(64)).expect("canonical missing generation");
    let failed_recovery =
        match lease.restore_head_for_recovery_retaining_lease(Some(&missing_generation)) {
            Ok(_) => panic!("unknown recovery generation must fail"),
            Err(failure) => failure,
        };
    let (_recovery_error, lease) = failed_recovery.into_error_and_lease();
    assert!(matches!(
        ProjectImportStore::begin_write(project.path()),
        Err(AssetRegistryError::ImportWriteFenceBusy { .. })
    ));

    let (recovered, lease) = lease
        .restore_head_for_recovery_retaining_lease(Some(&initial_generation))
        .unwrap_or_else(|_| panic!("restore original HEAD while retaining the lease"));
    assert_eq!(
        recovered.generation_sha256(),
        Some(&initial_generation),
        "lease recovery must not mistake the writer's original base for the current HEAD"
    );
    assert!(recovered
        .registry()
        .lookup_by_path("assets/indeterminate.bin")
        .is_none());
    assert!(matches!(
        ProjectImportStore::begin_write(project.path()),
        Err(AssetRegistryError::ImportWriteFenceBusy { .. })
    ));
    drop(lease);
    let second = ProjectImportStore::begin_write(project.path())
        .expect("second writer after recovery lease release");
    assert_eq!(second.base_generation_sha256(), Some(&initial_generation));
    drop(second);
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("reopen recovered store")
            .generation_sha256(),
        Some(&initial_generation)
    );
}

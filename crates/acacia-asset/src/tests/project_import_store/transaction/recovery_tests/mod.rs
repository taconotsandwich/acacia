use super::*;

#[test]
fn recovery_restores_a_prior_generation_as_the_only_active_head() {
    let project = tempfile::tempdir().expect("project");
    let mut original = ProjectImportStore::begin_write(project.path()).expect("original write");
    original
        .registry_mut()
        .register_authored_source("assets/original.bin", "TestAsset")
        .expect("register original");
    let original = original.commit().expect("commit original");
    let original_generation = original
        .generation_sha256()
        .expect("original generation")
        .clone();
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate");
    candidate.commit().expect("commit candidate");

    let recovered =
        ProjectImportStore::restore_head_for_recovery(project.path(), Some(&original_generation))
            .expect("restore original HEAD");

    assert_eq!(recovered.generation_sha256(), Some(&original_generation));
    assert!(
        recovered
            .registry()
            .lookup_by_path("assets/original.bin")
            .is_some()
    );
    assert!(
        recovered
            .registry()
            .lookup_by_path("assets/candidate.bin")
            .is_none()
    );
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("reopen recovered store")
            .generation_sha256(),
        Some(&original_generation)
    );
}

#[test]
fn recovery_can_restore_an_absent_original_head() {
    let project = tempfile::tempdir().expect("project");
    assert!(
        ProjectImportStore::open(project.path())
            .expect("open empty store")
            .generation_sha256()
            .is_none()
    );
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate");
    candidate.commit().expect("commit candidate");

    let recovered = ProjectImportStore::restore_head_for_recovery(project.path(), None)
        .expect("restore absent HEAD");

    assert!(recovered.generation_sha256().is_none());
    assert!(recovered.registry().all_entries().is_empty());
    assert!(
        ProjectImportStore::open(project.path())
            .expect("reopen empty store")
            .generation_sha256()
            .is_none()
    );
}

#[test]
fn recovery_rejects_an_unknown_generation_without_changing_head() {
    let project = tempfile::tempdir().expect("project");
    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate");
    let candidate = candidate.commit().expect("commit candidate");
    let candidate_generation = candidate
        .generation_sha256()
        .expect("candidate generation")
        .clone();
    let missing_generation =
        Sha256Digest::parse(&"0".repeat(64)).expect("canonical missing generation");

    assert!(
        ProjectImportStore::restore_head_for_recovery(project.path(), Some(&missing_generation))
            .is_err()
    );
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("reopen candidate")
            .generation_sha256(),
        Some(&candidate_generation)
    );
}

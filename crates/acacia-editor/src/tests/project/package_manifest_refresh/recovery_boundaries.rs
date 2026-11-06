use super::*;

#[test]
fn recorded_candidate_before_head_publication_recovers_original_state() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nname = \"original\"\n";
    let candidate_manifest = b"[project]\nname = \"candidate\"\n";
    write_manifest(project.path(), original_manifest);
    let original_head = commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let mut write = refresh
        .begin_import_write()
        .expect("begin fenced candidate write");
    write
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate source");
    let candidate_head = write
        .candidate_generation_sha256()
        .expect("predict candidate generation");
    refresh
        .record_candidate_head(Some(&candidate_head))
        .expect("record candidate HEAD");
    drop(write);
    drop(refresh);

    recover_interrupted_package_refresh(project.path()).expect("recover pre-publication crash");

    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("original store")
            .generation_sha256(),
        Some(&original_head)
    );
    assert_eq!(
        std::fs::read(project.path().join("acacia.toml")).expect("original manifest"),
        original_manifest
    );
    assert!(!journal_directory(project.path()).exists());
}

#[test]
fn pending_recovery_removes_candidate_head_when_original_was_absent() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nname = \"original\"\n";
    let candidate_manifest = b"[project]\nname = \"candidate\"\n";
    write_manifest(project.path(), original_manifest);
    assert!(
        ProjectImportStore::open(project.path())
            .expect("empty store")
            .generation_sha256()
            .is_none()
    );
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (_candidate_head, import_lease) =
        record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    drop(import_lease);
    drop(refresh);

    recover_interrupted_package_refresh(project.path()).expect("recover absent original HEAD");

    assert!(
        ProjectImportStore::open(project.path())
            .expect("restored empty store")
            .generation_sha256()
            .is_none()
    );
    assert_eq!(
        std::fs::read(project.path().join("acacia.toml")).expect("original manifest"),
        original_manifest
    );
}

#[test]
fn committed_recovery_republishes_candidate_when_current_head_is_original() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nname = \"original\"\n";
    let candidate_manifest = b"[project]\nname = \"candidate\"\n";
    write_manifest(project.path(), original_manifest);
    let original_head = commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (candidate_head, import_lease) =
        record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    assert_eq!(
        refresh
            .mark_committed(Some(&candidate_head))
            .expect("mark committed"),
        None
    );
    let (_store, import_lease) = import_lease
        .restore_head_for_recovery_retaining_lease(Some(&original_head))
        .unwrap_or_else(|failure| {
            let (error, _lease) = failure.into_error_and_lease();
            panic!("restore original HEAD for crash fixture: {error}");
        });
    drop(import_lease);
    drop(refresh);

    recover_interrupted_package_refresh(project.path()).expect("recover committed candidate");

    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("candidate store")
            .generation_sha256(),
        Some(&candidate_head)
    );
    assert_eq!(
        std::fs::read(project.path().join("acacia.toml")).expect("candidate manifest"),
        candidate_manifest
    );
}

#[test]
fn committed_recovery_rejects_a_missing_candidate_generation() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nname = \"original\"\n";
    let candidate_manifest = b"[project]\nname = \"candidate\"\n";
    write_manifest(project.path(), original_manifest);
    commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    let (candidate_head, import_lease) =
        record_and_commit_generation(&refresh, project.path(), "assets/candidate.bin");
    assert_eq!(
        refresh
            .mark_committed(Some(&candidate_head))
            .expect("mark committed"),
        None
    );
    let generation = refresh
        .write_fence
        .open()
        .expect("fenced candidate store")
        .root()
        .join("generations")
        .join(candidate_head.as_str());
    std::fs::remove_dir_all(&generation).expect("remove candidate generation");
    drop(import_lease);
    drop(refresh);

    let error = recover_interrupted_package_refresh(project.path())
        .expect_err("missing committed generation must fail closed");

    assert!(error.contains("validate committed project import generation"));
    assert!(journal_directory(project.path()).is_dir());
}

#[test]
fn malformed_candidate_head_record_fails_closed() {
    let project = tempfile::tempdir().expect("project");
    let original_manifest = b"[project]\nname = \"original\"\n";
    let candidate_manifest = b"[project]\nname = \"candidate\"\n";
    write_manifest(project.path(), original_manifest);
    commit_generation(project.path(), "assets/original.bin");
    let refresh = begin_refresh(project.path(), candidate_manifest);
    refresh.publish_candidate().expect("publish candidate");
    std::fs::write(
        refresh.journal_root.join(CANDIDATE_HEAD_FILE),
        b"not-a-sha256\n",
    )
    .expect("write malformed candidate HEAD");
    drop(refresh);

    let error = recover_interrupted_package_refresh(project.path())
        .expect_err("malformed candidate HEAD must fail closed");

    assert!(error.contains("candidate-head is invalid"));
    assert!(journal_directory(project.path()).is_dir());
}

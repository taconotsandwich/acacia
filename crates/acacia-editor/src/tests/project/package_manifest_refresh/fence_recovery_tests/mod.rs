use super::*;

#[cfg(unix)]
#[test]
fn cache_root_symlink_cannot_redirect_retired_journal_cleanup() {
    use std::os::unix::fs::symlink;

    let project = tempfile::tempdir().expect("project");
    let outside = tempfile::tempdir().expect("outside cache");
    let retired = outside.path().join("package-refresh.retired.external");
    std::fs::create_dir(&retired).expect("outside retired journal");
    let sentinel = retired.join("sentinel");
    std::fs::write(&sentinel, b"outside").expect("outside sentinel");
    symlink(outside.path(), project.path().join(".acacia-cache")).expect("redirect package cache");

    let error = recover_interrupted_package_refresh(project.path())
        .expect_err("cache symlink must fail closed");

    assert!(error.contains("not a regular directory"));
    assert_eq!(
        std::fs::read(&sentinel).expect("outside sentinel survives"),
        b"outside"
    );
    assert!(retired.is_dir());
}

#[cfg(unix)]
#[test]
fn journal_and_staging_symlinks_cannot_redirect_recovery_cleanup() {
    use std::os::unix::fs::symlink;

    for entry in ["package-refresh", "package-refresh.staging"] {
        let project = tempfile::tempdir().expect("project");
        let cache = project.path().join(".acacia-cache");
        std::fs::create_dir(&cache).expect("project cache");
        let outside = tempfile::tempdir().expect("outside journal");
        let sentinel = outside.path().join("sentinel");
        std::fs::write(&sentinel, entry.as_bytes()).expect("outside sentinel");
        symlink(outside.path(), cache.join(entry)).expect("redirect journal entry");

        let error = recover_interrupted_package_refresh(project.path())
            .expect_err("journal symlink must fail closed");

        assert!(error.contains("not a directory"));
        assert_eq!(
            std::fs::read(&sentinel).expect("outside sentinel survives"),
            entry.as_bytes()
        );
    }
}

#[test]
fn retired_journal_with_failed_fence_clear_retries_without_replaying_commit() {
    let project = tempfile::tempdir().expect("project");
    std::fs::write(
        project.path().join("acacia.toml"),
        b"[project]\nname = \"original\"\n",
    )
    .expect("write original manifest");
    let mut original = ProjectImportStore::begin_write(project.path()).expect("original write");
    original
        .registry_mut()
        .register_authored_source("assets/original.bin", "TestAsset")
        .expect("register original asset");
    original.commit().expect("commit original generation");

    let refresh = PackageManifestRefresh::begin(project.path(), |_| {
        Ok(b"[project]\nname = \"candidate\"\n".to_vec())
    })
    .expect("begin refresh");
    refresh.publish_candidate().expect("publish candidate");
    let mut write = refresh.begin_import_write().expect("candidate write");
    write
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate asset");
    let candidate_head = write
        .candidate_generation_sha256()
        .expect("predict candidate generation");
    refresh
        .record_candidate_head(Some(&candidate_head))
        .expect("record candidate HEAD");
    let (candidate, import_lease) = write.commit_retaining_lease().unwrap_or_else(|failure| {
        let (error, _lease) = failure.into_error_and_lease();
        panic!("commit candidate generation: {error}");
    });
    assert_eq!(candidate.generation_sha256(), Some(&candidate_head));
    drop(candidate);
    assert_eq!(
        refresh
            .mark_committed(Some(&candidate_head))
            .expect("mark refresh committed"),
        None
    );

    let marker = project.path().join(".acacia/imports/.write-fence");
    std::fs::remove_file(&marker).expect("remove marker for clear failure fixture");
    std::fs::create_dir(&marker).expect("replace marker with directory");
    let pending = match refresh.finish_with_import_lease(import_lease) {
        Ok(_lease) => panic!("non-file marker must retain pending cleanup"),
        Err(pending) => pending,
    };

    assert!(pending
        .message()
        .contains("durable write-fence clearing remains pending"));
    assert!(!project.path().join(JOURNAL_DIRECTORY).exists());
    assert!(matches!(
        ProjectImportStore::open(project.path()),
        Err(acacia_asset::AssetRegistryError::ImportWriteFenceBusy { .. })
    ));
    assert!(matches!(
        ProjectImportStore::begin_write(project.path()),
        Err(acacia_asset::AssetRegistryError::ImportWriteFenceBusy { .. })
    ));

    std::fs::remove_dir(&marker).expect("repair marker fixture");
    if let Err(pending) = pending.retry() {
        let message = pending.message();
        drop(pending);
        panic!("retry fence clearing: {message}");
    }

    assert!(!marker.exists());
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("candidate store after retry")
            .generation_sha256(),
        Some(&candidate_head)
    );
    ProjectImportStore::begin_write(project.path())
        .expect("ordinary writer after fence clear retry");
}

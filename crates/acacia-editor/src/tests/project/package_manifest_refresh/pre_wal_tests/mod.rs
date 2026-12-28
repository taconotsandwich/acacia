use super::tests::assert_writer_lease_is_held;
use super::*;

fn seed_project(project: &Path) -> Sha256Digest {
    std::fs::write(project.join("original.acaprj"), b"[project]\n").expect("write original manifest");
    let mut write = ProjectImportStore::begin_write(project).expect("begin original write");
    write
        .registry_mut()
        .register_authored_source("assets/original.bin", "TestAsset")
        .expect("register original asset");
    write
        .commit()
        .expect("commit original generation")
        .generation_sha256()
        .expect("original generation")
        .clone()
}

#[test]
fn transform_rejection_does_not_publish_or_strand_the_write_fence() {
    let project = tempfile::tempdir().expect("project");
    seed_project(project.path());

    let error = PackageManifestRefresh::begin(project.path(), |_| {
        Err("injected manifest transform rejection".to_string())
    })
    .err()
    .expect("transform rejection must fail");

    assert!(error.contains("injected manifest transform rejection"));
    assert!(!project.path().join("caches/imports/.write-fence").exists());
    assert!(!journal_directory(project.path()).exists());
    ProjectImportStore::begin_write(project.path()).expect("transform rejection must release ordinary writers");
}

#[test]
fn pre_wal_io_failure_removes_staging_and_clears_the_write_fence() {
    let project = tempfile::tempdir().expect("project");
    seed_project(project.path());

    let error =
        PackageManifestRefresh::begin_with_partial_staging_fault(project.path(), |_| Ok(b"[project]\n".to_vec()))
            .err()
            .expect("pre-WAL fault must fail");

    assert!(error.contains("injected failure after staging the original package manifest"));
    assert!(!project.path().join("caches/imports/.write-fence").exists());
    assert!(!staging_directory(project.path()).exists());
    assert!(!journal_directory(project.path()).exists());
    assert!(ProjectImportStore::open(project.path()).is_ok());
    ProjectImportStore::begin_write(project.path()).expect("pre-WAL failure must release ordinary writers");
}

#[test]
fn live_refresh_fence_rejects_external_import_writers() {
    let project = tempfile::tempdir().expect("project");
    let original_head = seed_project(project.path());
    let manifest_path = acacia_project::manifest::find_project_manifest(project.path()).unwrap();
    let original_manifest = std::fs::read(&manifest_path).expect("original manifest");
    let refresh = PackageManifestRefresh::begin(project.path(), |_| Ok(b"[project]\nversion = \"0.2.0\"\n".to_vec()))
        .expect("begin refresh");
    refresh.publish_candidate().expect("publish candidate");

    drop(assert_writer_lease_is_held(project.path()));
    assert_eq!(
        refresh.rollback_manifest_only("writer rejected"),
        Ok("writer rejected".to_string())
    );
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("original store")
            .generation_sha256(),
        Some(&original_head)
    );
    assert_eq!(
        std::fs::read(acacia_project::manifest::find_project_manifest(std::path::Path::new(&project.path())).unwrap())
            .expect("restored manifest"),
        original_manifest
    );
}

#[test]
fn live_refresh_fence_rejects_external_store_reads_during_the_candidate_manifest_window() {
    let project = tempfile::tempdir().expect("project");
    let original_head = seed_project(project.path());
    let manifest_path = acacia_project::manifest::find_project_manifest(project.path()).unwrap();
    let original_manifest = std::fs::read(&manifest_path).expect("original manifest");
    let refresh = PackageManifestRefresh::begin(project.path(), |_| Ok(b"[project]\nversion = \"0.2.0\"\n".to_vec()))
        .expect("begin refresh");
    refresh.publish_candidate().expect("publish candidate");

    assert_eq!(
        std::fs::read(&manifest_path).expect("candidate manifest"),
        b"[project]\nversion = \"0.2.0\"\n"
    );
    assert_eq!(
        refresh
            .write_fence
            .open()
            .expect("fenced original store")
            .generation_sha256(),
        Some(&original_head)
    );
    drop(assert_writer_lease_is_held(project.path()));
    assert_eq!(
        refresh.rollback_manifest_only("reader rejected"),
        Ok("reader rejected".to_string())
    );
    assert_eq!(
        ProjectImportStore::open(project.path())
            .expect("original store")
            .generation_sha256(),
        Some(&original_head)
    );
    assert_eq!(
        std::fs::read(acacia_project::manifest::find_project_manifest(std::path::Path::new(&project.path())).unwrap())
            .expect("restored manifest"),
        original_manifest
    );
    assert!(!journal_directory(project.path()).exists());
}

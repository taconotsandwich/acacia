use super::package_test_support::{import_store_tree, package_aware_manifest};
use super::*;
use crate::session::{EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobStatus};
use acacia_file_lock::{FileLock, TryLockError};
use std::fs::File;

fn assert_writer_lease_is_held(project: &Path) -> File {
    let lock_path = project.join("caches/imports/.writer.lock");
    let probe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)
        .expect("open writer lock probe");
    match FileLock::try_lock(probe) {
        Err(TryLockError::WouldBlock(probe)) => probe,
        Err(TryLockError::Error(error)) => {
            panic!("writer lock probe failed: {error}")
        }
        Ok(_) => panic!("writer lock probe unexpectedly acquired the retained lease"),
    }
}

fn edit_manifest_and_reject(project_root: &Path) -> Result<DescriptorManifest, String> {
    std::fs::write(
        project_root.join("acacia.toml"),
        b"[project]\nname = \"external-edit\"\n",
    )
    .map_err(|error| format!("write external manifest edit: {error}"))?;
    Err("injected component manifest rejection after external edit".to_string())
}

fn reject_live_recovery_reload(_project_root: &Path) -> Result<DescriptorManifest, String> {
    Err("injected live package recovery reload failure".to_string())
}

#[test]
fn package_route_commit_marker_failure_rolls_back_disk_and_session() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-marker-rollback");
    let (mut session, _) =
        EditorSession::create_project(&project_dir, None).expect("create project");
    session.set_component_manifest_resolver(package_aware_manifest);
    let source = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source.parent().expect("source parent")).expect("create source parent");
    std::fs::write(&source, b"package-owned-source").expect("write package source");
    let root_id = session.snapshot().nodes[0].id.clone();
    assert_eq!(
        session.rename_node(&root_id, "History Sentinel").status,
        EditorCommandStatus::Succeeded
    );
    session.inject_package_refresh_commit_marker_fault();
    let mut host = EditorFixture::with_session(session);
    let manifest_path = project_dir.join("acacia.toml");
    let original_manifest = std::fs::read(&manifest_path).expect("original manifest");
    let original_store = import_store_tree(&project_dir);
    let original_snapshot = host.session.snapshot();

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );

    let error = response.error.expect("commit marker fault must fail");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(
        error
            .message
            .contains("injected failure before package refresh commit marker")
    );
    assert_eq!(
        std::fs::read(&manifest_path).expect("restored manifest"),
        original_manifest
    );
    assert_eq!(import_store_tree(&project_dir), original_store);
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
    let after = host.session.snapshot();
    assert_eq!(after.assets, original_snapshot.assets);
    assert_eq!(
        after.component_descriptors,
        original_snapshot.component_descriptors
    );
    assert_eq!(after.can_undo, original_snapshot.can_undo);
    assert_eq!(after.dirty_state, original_snapshot.dirty_state);
    assert!(
        !host
            .session
            .project_import_service()
            .expect("original import service")
            .has_importer_for_file(Path::new("hero.aseprite"))
            .expect("query importer"),
        "failed package refresh must not install the candidate import service"
    );
}

#[test]
fn package_route_rejects_queued_and_running_asset_imports_without_disk_changes() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-import-preflight");
    let (mut session, _) =
        EditorSession::create_project(&project_dir, None).expect("create project");
    let import_job = session.enqueue_job(EditorJobKind::ImportAssets, "Import sentinel");
    let manifest_path = project_dir.join("acacia.toml");
    let original_manifest = std::fs::read(&manifest_path).expect("original manifest");
    let original_store = import_store_tree(&project_dir);
    let request = || {
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        )
    };

    let mut host = EditorFixture::with_session(session);
    let queued = host.dispatch(request());
    let queued_error = queued.error.expect("queued import must reject refresh");
    assert_eq!(queued_error.kind, EditorHostErrorKind::State);
    assert!(
        queued_error
            .message
            .contains("asset imports are queued or running")
    );

    assert_eq!(
        host.session.start_job(import_job).status,
        EditorCommandStatus::Succeeded
    );
    let running = host.dispatch(request());
    let running_error = running.error.expect("running import must reject refresh");
    assert_eq!(running_error.kind, EditorHostErrorKind::State);
    assert!(
        running_error
            .message
            .contains("asset imports are queued or running")
    );

    assert_eq!(
        std::fs::read(&manifest_path).expect("unchanged manifest"),
        original_manifest
    );
    assert_eq!(import_store_tree(&project_dir), original_store);
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
}

#[test]
fn committed_cleanup_fault_blocks_import_access_until_route_retry() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-cleanup-retry");
    let (mut session, _) =
        EditorSession::create_project(&project_dir, None).expect("create project");
    session.set_component_manifest_resolver(package_aware_manifest);
    let source = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source.parent().expect("source parent")).expect("create source parent");
    std::fs::write(&source, b"package-owned-source").expect("write package source");
    session.inject_package_refresh_retirement_fault();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );

    assert!(
        response.is_success(),
        "committed refresh failed: {response:?}"
    );
    assert!(host.session.package_refresh_recovery_pending());
    assert!(
        acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .is_dir()
    );
    let blocked = host
        .session
        .project_import_service()
        .expect_err("pending cleanup must block import access");
    assert!(
        blocked
            .to_string()
            .contains("project import writes remain blocked")
    );
    for api in [
        "Acacia.Editor.EditorApplication.EnterPlayMode",
        "Acacia.Editor.Build.BuildScripts",
    ] {
        let blocked_route = host.dispatch(EditorHostRequest::new(api));
        let error = blocked_route
            .error
            .expect("project operation must be blocked during recovery");
        assert_eq!(error.kind, EditorHostErrorKind::State);
        assert!(
            error
                .message
                .contains("until package refresh recovery succeeds")
        );
    }

    let retry = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Packages.EnginePackages.GetPackages",
    ));

    assert!(retry.is_success(), "cleanup retry failed: {retry:?}");
    assert!(!host.session.package_refresh_recovery_pending());
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
    assert!(
        host.session
            .project_import_service()
            .expect("recovered import service")
            .has_importer_for_file(Path::new("hero.aseprite"))
            .expect("query importer")
    );
}

#[test]
fn pending_recovery_allows_job_listing_but_blocks_mutating_job_routes() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-job-recovery-gate");
    let (mut session, _) =
        EditorSession::create_project(&project_dir, None).expect("create project");
    session.set_component_manifest_resolver(package_aware_manifest);
    session.inject_package_refresh_retirement_fault();
    let mut host = EditorFixture::with_session(session);
    let refresh = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );
    assert!(
        refresh.is_success(),
        "committed refresh failed: {refresh:?}"
    );
    assert!(host.session.package_refresh_recovery_pending());

    let build_job = host.session.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::BuildScripts, "Build scripts sentinel")
            .with_operation(EditorJobOperation::BuildScripts),
    );
    let import_job = host.session.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::ImportAssets, "Import asset sentinel").with_operation(
            EditorJobOperation::ImportAsset("assets/pending.txt".to_string()),
        ),
    );
    let manifest_before =
        std::fs::read(project_dir.join("acacia.toml")).expect("committed manifest");
    drop(assert_writer_lease_is_held(&project_dir));
    let head_path = project_dir.join("caches/imports/assets.registry");
    let head_before = std::fs::read(&head_path).expect("committed raw HEAD");
    let snapshot_before = host.session.snapshot();

    let list = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Jobs.List"));
    assert!(
        list.is_success(),
        "read-only job listing was blocked: {list:?}"
    );
    let EditorHostValue::List(listed_jobs) = list.value.expect("job list value") else {
        panic!("job listing must return a list");
    };
    assert_eq!(listed_jobs.len(), 2);
    for job_id in [build_job, import_job] {
        let blocked = host.dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Jobs.Run")
                .with_argument("id", job_id.as_u64().into()),
        );
        let error = blocked
            .error
            .expect("mutating job execution must be blocked during recovery");
        assert_eq!(error.kind, EditorHostErrorKind::State);
        assert!(
            error
                .message
                .contains("until package refresh recovery succeeds")
        );
    }
    let blocked_next = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Jobs.RunNext"));
    assert_eq!(
        blocked_next
            .error
            .expect("run-next must be blocked during recovery")
            .kind,
        EditorHostErrorKind::State
    );
    let blocked_enqueue = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Jobs.EnqueueImportAsset")
            .with_argument("path", "assets/pending.txt".into()),
    );
    assert_eq!(
        blocked_enqueue
            .error
            .expect("mutating job enqueue must be blocked during recovery")
            .kind,
        EditorHostErrorKind::State
    );

    let jobs = host.session.jobs();
    assert_eq!(jobs.len(), 2, "blocked enqueue must not add a job");
    assert!(jobs.iter().all(|job| job.status == EditorJobStatus::Queued));
    assert_eq!(
        std::fs::read(project_dir.join("acacia.toml")).expect("unchanged manifest"),
        manifest_before
    );
    assert_eq!(
        std::fs::read(&head_path).expect("unchanged raw HEAD"),
        head_before
    );
    assert_eq!(host.session.snapshot().assets, snapshot_before.assets);
}

#[test]
fn marker_sync_and_retirement_failure_is_not_reported_as_success() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-combined-durability-fault");
    let (mut session, _) =
        EditorSession::create_project(&project_dir, None).expect("create project");
    session.set_component_manifest_resolver(package_aware_manifest);
    let source = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source.parent().expect("source parent")).expect("create source parent");
    std::fs::write(&source, b"package-owned-source").expect("write package source");
    session.inject_package_refresh_commit_marker_sync_fault();
    session.inject_package_refresh_retirement_fault();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );

    let error = response
        .error
        .expect("unqualified composed durability must not report success");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("visible but not durably qualified"));
    assert!(host.session.package_refresh_recovery_pending());
    assert!(
        acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .is_dir()
    );
    assert!(
        host.session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/sprites/hero.aseprite")
    );

    let retry = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Packages.EnginePackages.GetPackages",
    ));

    assert!(retry.is_success(), "durability retry failed: {retry:?}");
    assert!(!host.session.package_refresh_recovery_pending());
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
    assert!(
        host.session
            .project_import_service()
            .expect("qualified import service")
            .has_importer_for_file(Path::new("hero.aseprite"))
            .expect("query importer")
    );
}

#[test]
fn live_committed_recovery_reinstalls_the_stale_session_package_state() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-live-static-recovery");
    let (mut stale_session, _) =
        EditorSession::create_project(&project_dir, None).expect("create project");
    stale_session.set_component_manifest_resolver(package_aware_manifest);
    let root_id = stale_session.snapshot().nodes[0].id.clone();
    assert_eq!(
        stale_session
            .rename_node(&root_id, "History Sentinel")
            .status,
        EditorCommandStatus::Succeeded
    );
    let source = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source.parent().expect("source parent")).expect("create source parent");
    std::fs::write(&source, b"package-owned-source").expect("write package source");
    assert!(
        !stale_session
            .project_import_service()
            .expect("original import service")
            .has_importer_for_file(Path::new("hero.aseprite"))
            .expect("query original importer")
    );
    assert!(stale_session.snapshot().component_descriptors.is_empty());

    let (mut writer_session, _) =
        EditorSession::open_project(&project_dir).expect("open independent writer session");
    writer_session.set_component_manifest_resolver(package_aware_manifest);
    writer_session.inject_package_refresh_retirement_fault();
    let mut writer_host = EditorFixture::with_session(writer_session);
    let refresh = writer_host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );
    assert!(
        refresh.is_success(),
        "committed refresh failed: {refresh:?}"
    );
    assert!(writer_host.session.package_refresh_recovery_pending());
    drop(assert_writer_lease_is_held(&project_dir));
    let head_path = project_dir.join("caches/imports/assets.registry");
    let committed_head = std::fs::read(&head_path).expect("committed raw HEAD");
    assert!(
        writer_host
            .session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/sprites/hero.aseprite")
    );
    drop(writer_host);
    assert!(
        acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .is_dir()
    );
    assert!(matches!(
        acacia_asset::ProjectImportStore::open(&project_dir),
        Err(acacia_asset::AssetRegistryError::ImportRecoveryPending { .. })
    ));

    let mut stale_host = EditorFixture::with_session(stale_session);
    let recovery = stale_host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Packages.EnginePackages.GetPackages",
    ));

    assert!(
        recovery.is_success(),
        "live committed recovery failed: {recovery:?}"
    );
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
    let recovered_store =
        acacia_asset::ProjectImportStore::open(&project_dir).expect("recovered import store");
    let recovered_generation = recovered_store
        .generation_sha256()
        .expect("recovered generation");
    assert_eq!(
        std::fs::read(&head_path).expect("recovered raw HEAD"),
        committed_head
    );
    assert!(
        std::str::from_utf8(&committed_head)
            .expect("committed HEAD is UTF-8")
            .contains(recovered_generation.as_str())
    );
    assert!(
        stale_host
            .session
            .project_import_service()
            .expect("reinstalled import service")
            .has_importer_for_file(Path::new("hero.aseprite"))
            .expect("query reinstalled importer")
    );
    let recovered_snapshot = stale_host.session.snapshot();
    assert!(
        recovered_snapshot
            .assets
            .iter()
            .any(|asset| asset.path == "assets/sprites/hero.aseprite")
    );
    assert_eq!(
        recovered_snapshot.component_descriptors,
        audio_listener_manifest().components
    );
    assert!(
        recovered_snapshot.can_undo,
        "live recovery must preserve unrelated authoring history"
    );
}

#[test]
fn failed_live_recovery_reload_stays_gated_and_retries_without_a_wal() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-live-reload-retry");
    let (mut stale_session, _) =
        EditorSession::create_project(&project_dir, None).expect("create project");
    stale_session.set_component_manifest_resolver(package_aware_manifest);
    let stale_snapshot = stale_session.snapshot();
    let source = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source.parent().expect("source parent")).expect("create source parent");
    std::fs::write(&source, b"package-owned-source").expect("write package source");

    let (mut writer_session, _) =
        EditorSession::open_project(&project_dir).expect("open independent writer session");
    writer_session.set_component_manifest_resolver(package_aware_manifest);
    writer_session.inject_package_refresh_retirement_fault();
    let mut writer_host = EditorFixture::with_session(writer_session);
    let refresh = writer_host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );
    assert!(
        refresh.is_success(),
        "committed refresh failed: {refresh:?}"
    );
    drop(writer_host);
    assert!(
        acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .is_dir()
    );

    stale_session.set_component_manifest_resolver(reject_live_recovery_reload);
    let mut stale_host = EditorFixture::with_session(stale_session);
    let rejected = stale_host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Packages.EnginePackages.GetPackages",
    ));

    let error = rejected
        .error
        .expect("rejected session reload must fail live recovery");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(
        error
            .message
            .contains("injected live package recovery reload failure")
    );
    assert!(stale_host.session.package_refresh_recovery_pending());
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
    assert!(acacia_asset::ProjectImportStore::open(&project_dir).is_ok());
    let still_stale = stale_host.session.snapshot();
    assert_eq!(still_stale.assets, stale_snapshot.assets);
    assert_eq!(
        still_stale.component_descriptors,
        stale_snapshot.component_descriptors
    );
    let blocked = stale_host.dispatch(EditorHostRequest::new("Acacia.Editor.Build.BuildScripts"));
    assert_eq!(
        blocked
            .error
            .expect("failed reload must retain the host recovery gate")
            .kind,
        EditorHostErrorKind::State
    );

    stale_host
        .session
        .set_component_manifest_resolver(package_aware_manifest);
    let retry = stale_host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Packages.EnginePackages.GetPackages",
    ));

    assert!(
        retry.is_success(),
        "deferred session reload retry failed: {retry:?}"
    );
    assert!(!stale_host.session.package_refresh_recovery_pending());
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
    assert!(
        stale_host
            .session
            .project_import_service()
            .expect("reinstalled import service")
            .has_importer_for_file(Path::new("hero.aseprite"))
            .expect("query reinstalled importer")
    );
    let recovered_snapshot = stale_host.session.snapshot();
    assert!(
        recovered_snapshot
            .assets
            .iter()
            .any(|asset| asset.path == "assets/sprites/hero.aseprite")
    );
    assert_eq!(
        recovered_snapshot.component_descriptors,
        audio_listener_manifest().components
    );
}

#[test]
fn failed_early_manifest_rollback_sets_the_session_recovery_gate() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-early-rollback-gate");
    let (mut session, _) =
        EditorSession::create_project(&project_dir, None).expect("create project");
    session.set_component_manifest_resolver(edit_manifest_and_reject);
    let original_snapshot = session.snapshot();
    let mut host = EditorFixture::with_session(session);

    let refresh = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );

    let error = refresh
        .error
        .expect("failed manifest-only rollback must reject the refresh");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(
        error
            .message
            .contains("injected component manifest rejection after external edit")
    );
    assert!(error.message.contains("recovery is required"));
    assert!(host.session.package_refresh_recovery_pending());
    assert!(
        acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .is_dir()
    );
    assert_eq!(
        std::fs::read(project_dir.join("acacia.toml")).expect("external manifest edit"),
        b"[project]\nname = \"external-edit\"\n"
    );

    let blocked = host.dispatch(EditorHostRequest::new("Acacia.Editor.Build.BuildScripts"));
    let blocked_error = blocked
        .error
        .expect("session must be gated after failed early rollback");
    assert_eq!(blocked_error.kind, EditorHostErrorKind::State);
    assert!(
        blocked_error
            .message
            .contains("until package refresh recovery succeeds")
    );
    assert_eq!(host.session.snapshot().assets, original_snapshot.assets);
}

use super::*;

#[test]
fn opening_a_project_recovers_pending_manifest_and_import_head_together() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-recovery-open");
    let (session, _) = EditorSession::create_project(&project_dir, None).expect("create project");
    let original_manifest =
        std::fs::read(project_dir.join("acacia.toml")).expect("original manifest");
    let original_head = acacia_asset::ProjectImportStore::open(&project_dir)
        .expect("original import store")
        .generation_sha256()
        .cloned();
    drop(session);
    let refresh = crate::project::PackageManifestRefresh::begin(&project_dir, |original| {
        engine_packages_manifest_bytes(
            &project_dir,
            original,
            &["acacia-import-aseprite".to_string()],
        )
    })
    .expect("begin WAL");
    refresh.publish_candidate().expect("publish candidate");
    let mut write = refresh
        .begin_import_write()
        .expect("candidate fenced import write");
    write
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate source");
    let expected_candidate_head = write
        .candidate_generation_sha256()
        .expect("predict candidate import HEAD");
    refresh
        .record_candidate_head(Some(&expected_candidate_head))
        .expect("record candidate import HEAD");
    let candidate_head = write
        .commit()
        .expect("commit candidate import HEAD")
        .generation_sha256()
        .cloned();
    assert_eq!(candidate_head.as_ref(), Some(&expected_candidate_head));
    assert_ne!(candidate_head, original_head);
    drop(refresh);

    let (reopened, _) = EditorSession::open_project(&project_dir).expect("recover and reopen");

    assert_eq!(
        std::fs::read(project_dir.join("acacia.toml")).expect("recovered manifest"),
        original_manifest
    );
    assert_eq!(
        acacia_asset::ProjectImportStore::open(&project_dir)
            .expect("recovered import store")
            .generation_sha256(),
        original_head.as_ref()
    );
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
    assert!(
        !reopened
            .project_import_service()
            .expect("reopened import service")
            .has_importer_for_file(Path::new("hero.aseprite"))
            .expect("query Aseprite importer")
    );
}

#[test]
fn package_routes_fail_closed_when_pending_recovery_conflicts_with_external_edit() {
    let temp = tempfile::tempdir().expect("project parent");
    let project_dir = temp.path().join("package-recovery-conflict");
    let (session, _) = EditorSession::create_project(&project_dir, None).expect("create project");
    let original_manifest =
        std::fs::read(project_dir.join("acacia.toml")).expect("original manifest");
    let refresh = crate::project::PackageManifestRefresh::begin(&project_dir, |original| {
        engine_packages_manifest_bytes(
            &project_dir,
            original,
            &["acacia-import-aseprite".to_string()],
        )
    })
    .expect("begin WAL");
    refresh.publish_candidate().expect("publish candidate");
    let external_manifest = b"[project]\nname = \"external-edit\"\n";
    std::fs::write(project_dir.join("acacia.toml"), external_manifest)
        .expect("write external manifest");
    drop(refresh);
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Packages.EnginePackages.GetPackages",
    ));

    let error = response.error.expect("conflicting recovery must fail");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("edited outside"));
    assert_eq!(
        std::fs::read(project_dir.join("acacia.toml")).expect("external manifest"),
        external_manifest
    );
    assert!(
        acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .is_dir()
    );
    assert!(host.session.package_refresh_recovery_pending());
    assert!(
        host.session
            .project_import_service()
            .expect_err("failed static recovery must block import access")
            .to_string()
            .contains("edited outside")
    );

    std::fs::write(project_dir.join("acacia.toml"), original_manifest).expect("repair manifest");
    let retry = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Packages.EnginePackages.GetPackages",
    ));

    assert!(retry.is_success(), "recovery retry failed: {retry:?}");
    assert!(!host.session.package_refresh_recovery_pending());
    assert!(host.session.project_import_service().is_ok());
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
}

fn edit_manifest_and_reject(project_root: &Path) -> Result<DescriptorManifest, String> {
    std::fs::write(
        project_root.join("acacia.toml"),
        b"[project]\nname = \"external-edit\"\n",
    )
    .map_err(|error| format!("write external manifest edit: {error}"))?;
    Err("injected component manifest rejection after external edit".to_string())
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

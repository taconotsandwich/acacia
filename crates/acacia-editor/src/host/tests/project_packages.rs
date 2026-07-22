use super::*;

#[test]
fn host_routes_launcher_open_project_and_recents() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let recents = temp.path().join("recents.toml");
    let launcher = LauncherService::with_recents_path(&recents);
    launcher.create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_parts(EditorSession::new(), launcher);

    let opened = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    let recents_response = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Launcher.Launcher.RecentProjects",
    ));

    assert!(opened.is_success());
    assert_eq!(host.session.snapshot().project_name, "sample-project");
    let Some(EditorHostValue::List(recents)) = recents_response.value else {
        panic!("expected recent project list");
    };
    assert_eq!(recents.len(), 1);
}

#[test]
fn launcher_project_routes_preflight_before_disk_or_recents_side_effects() {
    use acacia_editor_protocol::routes::api;

    let temp = tempfile::tempdir().unwrap();
    let current_project = temp.path().join("current-project");
    let open_candidate = temp.path().join("open-candidate");
    let create_candidate = temp.path().join("create-candidate");
    let recents = temp.path().join("recents.toml");
    let (mut session, _) = EditorSession::create_project(&current_project, None).unwrap();
    EditorSession::create_project(&open_candidate, None).unwrap();
    session
        .install_play_backend(LogPlayBackend::new(Vec::new()))
        .unwrap();
    session.enter_play_mode().unwrap();
    let mut fixture =
        EditorFixture::with_parts(session, LauncherService::with_recents_path(&recents));

    let open_response = fixture.dispatch(
        EditorHostRequest::new(api::LAUNCHER_LAUNCHER_OPEN_PROJECT)
            .with_argument("path", open_candidate.display().to_string().into()),
    );
    let create_response = fixture.dispatch(
        EditorHostRequest::new(api::LAUNCHER_LAUNCHER_CREATE_PROJECT)
            .with_argument("path", create_candidate.display().to_string().into()),
    );

    assert_eq!(
        open_response.error.unwrap().kind,
        EditorHostErrorKind::State
    );
    assert_eq!(
        create_response.error.unwrap().kind,
        EditorHostErrorKind::State
    );
    assert_eq!(
        fixture.session.project_path(),
        current_project.to_string_lossy()
    );
    assert!(fixture.session.recent_projects().is_empty());
    assert!(!create_candidate.exists());
}

fn reject_project_manifest(_project_root: &Path) -> Result<DescriptorManifest, String> {
    Err("candidate manifest rejected".to_string())
}

#[test]
fn launcher_project_routes_leave_session_disk_and_recents_untouched_on_prepare_failure() {
    use acacia_editor_protocol::routes::api;

    let temp = tempfile::tempdir().unwrap();
    let current_project = temp.path().join("current-project");
    let open_candidate = temp.path().join("open-candidate");
    let create_candidate = temp.path().join("create-candidate");
    let recents = temp.path().join("recents.toml");
    let (mut session, _) = EditorSession::create_project(&current_project, None).unwrap();
    EditorSession::create_project(&open_candidate, None).unwrap();
    session.set_component_manifest_resolver(reject_project_manifest);
    let mut fixture =
        EditorFixture::with_parts(session, LauncherService::with_recents_path(&recents));

    let open_response = fixture.dispatch(
        EditorHostRequest::new(api::LAUNCHER_LAUNCHER_OPEN_PROJECT)
            .with_argument("path", open_candidate.display().to_string().into()),
    );
    let create_response = fixture.dispatch(
        EditorHostRequest::new(api::LAUNCHER_LAUNCHER_CREATE_PROJECT)
            .with_argument("path", create_candidate.display().to_string().into()),
    );

    assert_eq!(
        open_response.error.unwrap().kind,
        EditorHostErrorKind::State
    );
    assert_eq!(
        create_response.error.unwrap().kind,
        EditorHostErrorKind::State
    );
    assert_eq!(
        fixture.session.project_path(),
        current_project.to_string_lossy()
    );
    assert!(fixture.session.recent_projects().is_empty());
    assert!(!create_candidate.exists());
}

#[test]
fn host_reapplies_component_manifest_after_open_project() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");

    // Author a project on disk whose startup world's root node carries an
    // AudioListener component, then persist it.
    let mut authoring = EditorState::default();
    crate::project::create_project_into_state(&mut authoring, &project_dir, None).unwrap();
    let mut nodes = authoring.snapshot().nodes;
    let mut listener = acacia_binary::Table::new();
    listener.insert("volume".to_string(), acacia_binary::Value::Float(0.25));
    nodes[0].components.insert(
        "AudioListener".to_string(),
        acacia_binary::Value::Table(listener),
    );
    authoring.set_nodes(nodes);
    crate::project::save_project_world_from_state(&mut authoring).unwrap();

    // Fresh host with the manifest installed, then open the authored project.
    let recents = temp.path().join("recents.toml");
    let mut host = EditorFixture::with_parts(
        EditorSession::new(),
        LauncherService::with_recents_path(&recents),
    );
    host.session
        .set_component_manifest(audio_listener_manifest());

    let opened = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(opened.is_success());

    // Select the loaded root node and confirm the typed component group.
    let root_id = host.session.snapshot().nodes[0].id.clone();
    host.session.select_node(&root_id);
    let typed = host
        .session
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume");
    assert!(
        typed.is_some(),
        "manifest must be re-applied after open so AudioListener renders typed"
    );
}

#[test]
fn host_engine_packages_routes_list_and_write_requested_packages() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("package-routes");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);

    let listed = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Packages.EnginePackages.GetPackages",
    ));
    assert!(listed.is_success(), "GetPackages failed: {listed:?}");
    let EditorHostValue::Object(fields) = listed.value.unwrap() else {
        panic!("GetPackages should return an object");
    };
    let EditorHostValue::List(enabled) = fields.get("enabled").unwrap() else {
        panic!("enabled should be a list");
    };
    assert!(
        enabled
            .iter()
            .any(|value| value.as_str() == Some("acacia-core")),
        "resolved package list must include required core package"
    );
    assert!(
        !enabled
            .iter()
            .any(|value| value.as_str() == Some("acacia-editor")),
        "project package list must not include editor tooling package"
    );

    let set = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-ui".into(), "acacia-render2d".into()]),
        ),
    );
    assert!(set.is_success(), "SetEnabled failed: {set:?}");
    let manifest = std::fs::read_to_string(project_dir.join("acacia.toml")).unwrap();
    assert!(manifest.contains(r#""acacia-ui""#));
    assert!(manifest.contains(r#""acacia-render2d""#));
    assert!(!manifest.contains("[plugins]"));
}

#[test]
fn host_engine_packages_set_rejects_required_engine_package() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("package-required");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled")
            .with_argument("enabled", EditorHostValue::List(vec!["acacia-core".into()])),
    );

    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_ui_authoring_requires_ui_package() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ui-package-boundary");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );

    let error = response.error.expect("UI authoring must be rejected");
    assert_eq!(error.kind, EditorHostErrorKind::Validation);
    assert!(error.message.contains("acacia-ui"));
    assert!(!project_dir.join("assets/ui/hud.html").exists());
}

#[test]
fn host_reports_missing_routes_and_bad_arguments() {
    let mut host = EditorFixture::new();

    let missing = host.dispatch(EditorHostRequest::new("missing.route"));
    assert_eq!(
        missing.error.unwrap().kind,
        EditorHostErrorKind::MissingRoute
    );

    let invalid = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Assets.EditorAssets.Import",
    ));
    assert_eq!(
        invalid.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[test]
fn host_reports_script_reload_state_policy_and_lock() {
    let mut host = EditorFixture::new();

    let initial = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.ScriptReloadState",
    ));
    assert!(initial.is_success());
    let initial_value = initial.value.as_ref().expect("state value");
    assert_eq!(string_field(initial_value, "state"), "Idle");
    assert_eq!(string_field(initial_value, "policy"), "ReloadAndContinue");
    assert!(!bool_field(initial_value, "locked"));

    let locked = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.LockScriptReload",
    ));
    assert!(locked.is_success());
    let after_lock = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.ScriptReloadState",
    ));
    assert!(bool_field(
        after_lock.value.as_ref().expect("state value"),
        "locked"
    ));

    let unlocked = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.UnlockScriptReload",
    ));
    assert!(unlocked.is_success());
    let after_unlock = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.ScriptReloadState",
    ));
    assert!(!bool_field(
        after_unlock.value.as_ref().expect("state value"),
        "locked"
    ));
}

#[test]
fn host_script_change_policy_accepts_only_canonical_names() {
    let mut host = EditorFixture::new();

    let accepted = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Scripting.SetScriptChangePolicy")
            .with_argument("policy", "ReloadAfterPlay".into()),
    );
    assert!(accepted.is_success());
    let value = accepted.value.as_ref().expect("policy value");
    assert_eq!(string_field(value, "policy"), "ReloadAfterPlay");

    let rejected = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Scripting.SetScriptChangePolicy")
            .with_argument("policy", "reload_after_play".into()),
    );
    assert_eq!(
        rejected.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn host_lists_builtin_importer_descriptors() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let launcher = LauncherService::new();
    launcher.create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_parts(EditorSession::new(), launcher);

    let opened = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(opened.is_success());

    let response = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters",
    ));

    let Some(EditorHostValue::List(importers)) = response.value else {
        panic!("expected importer list");
    };
    assert!(importers
        .iter()
        .any(|value| string_field(value, "id") == "copy"));
    assert!(importers
        .iter()
        .any(|value| string_field(value, "id") == "image"));
    assert!(importers
        .iter()
        .all(|value| !string_field(value, "displayName").contains("fallback")));
}

#[test]
fn host_commits_managed_import_outputs_to_project_assets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/sample.managed");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "managed").unwrap();
    let mut host = EditorFixture::with_session(session);
    let asset_id = "11111111-1111-4111-8111-111111111111";

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.ManagedAssetImporter.Commit").with_argument(
            "outputs",
            EditorHostValue::List(vec![object([
                ("asset", asset_id.into()),
                ("path", "assets/custom/sample.managed".into()),
                ("typeName", "ManagedSample".into()),
            ])]),
        ),
    );

    assert!(response.is_success());
    assert_eq!(response.value, Some(asset_id.into()));
    assert!(host.session.snapshot().assets.iter().any(|asset| {
        asset.id == asset_id
            && asset.path == "assets/custom/sample.managed"
            && asset.kind == "ManagedSample"
    }));
}

#[test]
fn host_rejects_managed_import_batch_without_partial_commit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let first_path = project_dir.join("assets/custom/first.managed");
    let second_path = project_dir.join("assets/custom/second.managed");
    std::fs::create_dir_all(first_path.parent().unwrap()).unwrap();
    std::fs::write(&first_path, "first").unwrap();
    std::fs::write(&second_path, "second").unwrap();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.ManagedAssetImporter.Commit").with_argument(
            "outputs",
            EditorHostValue::List(vec![
                object([
                    ("asset", "11111111-1111-4111-8111-111111111111".into()),
                    ("path", "assets/custom/first.managed".into()),
                    ("typeName", "ManagedSample".into()),
                ]),
                object([
                    ("asset", "not-an-asset-id".into()),
                    ("path", "assets/custom/second.managed".into()),
                    ("typeName", "ManagedSample".into()),
                ]),
            ]),
        ),
    );

    assert!(!response.is_success());
    assert!(host.session.snapshot().assets.iter().all(|asset| {
        asset.path != "assets/custom/first.managed" && asset.path != "assets/custom/second.managed"
    }));
}

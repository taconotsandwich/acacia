use super::package_test_support::{
    import_store_tree, package_aware_manifest, reject_after_staged_registry_refresh,
};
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
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path the test hands in.
    let root = temp.path().canonicalize().unwrap();
    let current_project = root.join("current-project");
    let open_candidate = root.join("open-candidate");
    let create_candidate = root.join("create-candidate");
    let recents = root.join("recents.toml");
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
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path the test hands in.
    let root = temp.path().canonicalize().unwrap();
    let current_project = root.join("current-project");
    let open_candidate = root.join("open-candidate");
    let create_candidate = root.join("create-candidate");
    let recents = root.join("recents.toml");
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
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.set_component_manifest_resolver(package_aware_manifest);
    let source = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, b"package-owned-source").unwrap();
    let original_root = session.snapshot().nodes[0].clone();
    assert_eq!(
        session
            .rename_node(&original_root.id, "Renamed Root")
            .status,
        EditorCommandStatus::Succeeded
    );
    assert!(session.snapshot().can_undo);
    let original_generation = acacia_asset::ProjectImportStore::open(&project_dir)
        .unwrap()
        .generation_sha256()
        .cloned();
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
    assert!(
        !host
            .session
            .project_import_service()
            .unwrap()
            .has_importer_for_file(Path::new("hero.aseprite"))
            .unwrap(),
        "the initial core-only service must not expose the optional Aseprite importer"
    );

    let set = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec![
                "acacia-ui".into(),
                "acacia-rendering2d".into(),
                "acacia-import-aseprite".into(),
            ]),
        ),
    );
    assert!(set.is_success(), "SetEnabled failed: {set:?}");
    let manifest = std::fs::read_to_string(project_dir.join("acacia.toml")).unwrap();
    assert!(manifest.contains(r#""acacia-ui""#));
    assert!(manifest.contains(r#""acacia-rendering2d""#));
    assert!(manifest.contains(r#""acacia-import-aseprite""#));
    assert!(!manifest.contains("[plugins]"));
    assert!(
        !acacia_paths::project_cache_dir(&project_dir)
            .join("package-refresh")
            .exists()
    );
    let snapshot = host.session.snapshot();
    assert!(
        snapshot
            .assets
            .iter()
            .any(|asset| asset.path == "assets/sprites/hero.aseprite"),
        "the committed registry must expose the source owned by the new package"
    );
    assert_eq!(
        snapshot.component_descriptors,
        audio_listener_manifest().components,
        "the committed component manifest must be resolved from the new package set"
    );
    assert!(
        snapshot.can_undo,
        "package refresh must preserve unrelated authoring history"
    );
    assert!(snapshot.dirty_state.world);
    assert!(!snapshot.dirty_state.asset_registry);
    assert!(
        host.session
            .project_import_service()
            .unwrap()
            .has_importer_for_file(Path::new("hero.aseprite"))
            .unwrap(),
        "the committed session service must expose the newly enabled importer"
    );
    assert_ne!(
        acacia_asset::ProjectImportStore::open(&project_dir)
            .unwrap()
            .generation_sha256()
            .cloned(),
        original_generation,
        "discovering the package-owned source must publish one new registry generation"
    );
    assert_eq!(host.session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(host.session.snapshot().nodes[0].name, original_root.name);
}

#[test]
fn host_engine_packages_set_rolls_back_disk_and_session_when_refresh_fails() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("package-refresh-rollback");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let source = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, b"package-owned-source").unwrap();
    session.set_component_manifest(audio_listener_manifest());
    session.set_component_manifest_resolver(reject_after_staged_registry_refresh);
    let root_id = session.snapshot().nodes[0].id.clone();
    assert_eq!(
        session.rename_node(&root_id, "History Sentinel").status,
        EditorCommandStatus::Succeeded
    );
    let mut host = EditorFixture::with_session(session);
    let manifest_path = project_dir.join("acacia.toml");
    let original_manifest = std::fs::read(&manifest_path).unwrap();
    let original_snapshot = host.session.snapshot();
    let original_store = import_store_tree(&project_dir);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );

    let error = response
        .error
        .expect("refresh failure must reject the route");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(
        error
            .message
            .contains("candidate manifest rejected after staged registry refresh"),
        "{error:?}"
    );
    assert_eq!(std::fs::read(&manifest_path).unwrap(), original_manifest);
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
            .unwrap()
            .has_importer_for_file(Path::new("hero.aseprite"))
            .unwrap(),
        "a failed refresh must retain the core-only import service"
    );
}

#[test]
fn host_engine_packages_set_rolls_back_when_candidate_service_rejects_the_registry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("package-disable-rollback");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.set_component_manifest_resolver(package_aware_manifest);
    let source = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, b"package-owned-source").unwrap();
    let mut host = EditorFixture::with_session(session);
    let enabled = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );
    assert!(
        enabled.is_success(),
        "initial package enable failed: {enabled:?}"
    );
    let manifest_path = project_dir.join("acacia.toml");
    let original_manifest = std::fs::read(&manifest_path).unwrap();
    let original_store = import_store_tree(&project_dir);
    let original_snapshot = host.session.snapshot();

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled")
            .with_argument("enabled", EditorHostValue::List(Vec::new())),
    );

    assert_eq!(
        response.error.expect("disable must fail").kind,
        EditorHostErrorKind::State
    );
    assert_eq!(std::fs::read(&manifest_path).unwrap(), original_manifest);
    assert_eq!(import_store_tree(&project_dir), original_store);
    let after = host.session.snapshot();
    assert_eq!(after.assets, original_snapshot.assets);
    assert_eq!(
        after.component_descriptors,
        original_snapshot.component_descriptors
    );
    assert!(
        host.session
            .project_import_service()
            .unwrap()
            .has_importer_for_file(Path::new("hero.aseprite"))
            .unwrap(),
        "a rejected disable must retain the package-enabled service"
    );
}

#[test]
fn host_engine_packages_set_rejects_dirty_asset_state_without_side_effects() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("package-dirty-preflight");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let source = project_dir.join("assets/custom/item.txt");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, b"item").unwrap();
    assert_eq!(
        session.register_asset("assets/custom/item.txt").status,
        EditorCommandStatus::Succeeded
    );
    let asset_id = session.snapshot().assets[0].id.clone();
    assert_eq!(
        session
            .set_asset_labels(&asset_id, vec!["dirty-sentinel".to_string()])
            .status,
        EditorCommandStatus::Succeeded
    );
    let mut host = EditorFixture::with_session(session);
    let manifest_path = project_dir.join("acacia.toml");
    let original_manifest = std::fs::read(&manifest_path).unwrap();
    let original_store = import_store_tree(&project_dir);
    let original_snapshot = host.session.snapshot();
    assert!(original_snapshot.dirty_state.asset_registry);
    assert!(original_snapshot.can_undo);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );

    let error = response.error.expect("dirty preflight must fail");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(
        error
            .message
            .contains("asset registry to have no unsaved edits")
    );
    assert_eq!(std::fs::read(&manifest_path).unwrap(), original_manifest);
    assert_eq!(import_store_tree(&project_dir), original_store);
    let after = host.session.snapshot();
    assert_eq!(after.assets, original_snapshot.assets);
    assert_eq!(after.can_undo, original_snapshot.can_undo);
    assert_eq!(after.dirty_state, original_snapshot.dirty_state);
}

#[test]
fn host_engine_packages_set_rejects_active_play_without_side_effects() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("package-play-preflight");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session
        .install_play_backend(LogPlayBackend::new(Vec::new()))
        .unwrap();
    session.enter_play_mode().unwrap();
    let mut host = EditorFixture::with_session(session);
    let manifest_path = project_dir.join("acacia.toml");
    let original_manifest = std::fs::read(&manifest_path).unwrap();
    let original_store = import_store_tree(&project_dir);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled").with_argument(
            "enabled",
            EditorHostValue::List(vec!["acacia-import-aseprite".into()]),
        ),
    );

    let error = response.error.expect("active-play preflight must fail");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("while play mode is active"));
    assert_eq!(std::fs::read(&manifest_path).unwrap(), original_manifest);
    assert_eq!(import_store_tree(&project_dir), original_store);
    host.session.exit_play_mode().unwrap();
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

#[cfg(feature = "editor-package-acacia-rendering")]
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
    let copy = importers
        .iter()
        .find(|value| string_field(value, "id") == "copy")
        .expect("copy importer descriptor");
    assert_eq!(
        string_field(copy, "algorithmVersion"),
        "verbatim-typed-fonts-and-stylesheets"
    );
    assert_eq!(string_field(copy, "package"), "acacia-core");
    assert_eq!(string_field(copy, "stage"), "source");
    assert!(list_field(copy, "extensions").iter().all(|extension| {
        extension
            .as_str()
            .is_some_and(|value| value == value.to_ascii_lowercase() && !value.starts_with('.'))
    }));

    let image = importers
        .iter()
        .find(|value| string_field(value, "id") == "image")
        .expect("image importer descriptor");
    assert_eq!(string_field(image, "package"), "acacia-rendering");
    assert_eq!(string_field(image, "stage"), "source");
}

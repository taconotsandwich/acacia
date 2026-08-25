#[test]
fn set_project_setting_clamps_into_range() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "player");

    // Above-max clamps down to 7680.
    set_project_setting_journaled(&mut state, "player/default_width", "99999").unwrap();
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("default_width = 7680"));

    // Below-min clamps up to 320.
    set_project_setting_journaled(&mut state, "player/default_width", "10").unwrap();
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("default_width = 320"));
}

#[test]
fn set_project_setting_layer_names_indexed_write() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "layers");

    // Writing slot 0 then slot 3 produces a 32-token CSV with both set.
    set_project_setting_journaled(&mut state, "layers/layer_names[0]", "Default").unwrap();
    set_project_setting_journaled(&mut state, "layers/layer_names[3]", "UI").unwrap();

    let text = std::fs::read_to_string(&path).unwrap();
    let document = toml::from_str::<acacia_binary::Table>(&text).unwrap();
    let csv = document
        .get("layer_names")
        .and_then(acacia_binary::Value::as_str)
        .unwrap();
    let slots: Vec<&str> = csv.split(',').collect();
    assert_eq!(slots.len(), 32);
    assert_eq!(slots[0], "Default");
    assert_eq!(slots[3], "UI");
    assert_eq!(slots[1], "");
}

#[test]
fn set_project_setting_undo_restores_prior_bytes() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "player");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "default_width = 1280\n").unwrap();
    let before = std::fs::read(&path).unwrap();

    let op = set_project_setting_journaled(&mut state, "player/default_width", "1920").unwrap();
    let after_edit = std::fs::read(&path).unwrap();
    assert_ne!(after_edit, before);

    op.undo().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);

    op.redo().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), after_edit);
}

#[test]
fn set_project_setting_undo_deletes_created_file() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "player");
    assert!(!path.exists());

    let op = set_project_setting_journaled(&mut state, "player/default_width", "2560").unwrap();
    assert!(op.created);
    assert!(path.exists());

    // Undoing the very first edit (which created the file) removes it again.
    op.undo().unwrap();
    assert!(!path.exists());
}

#[test]
fn set_project_setting_rejects_unknown_category_and_field() {
    let (_temp, mut state) = state_with_settings();

    assert!(matches!(
        set_project_setting_journaled(&mut state, "ghost/foo", "1"),
        Err(EditorProjectError::UnknownSettingsCategory(_))
    ));
    assert!(matches!(
        set_project_setting_journaled(&mut state, "player/missing", "1"),
        Err(EditorProjectError::UnknownSettingsField { .. })
    ));
    assert!(matches!(
        set_project_setting_journaled(&mut state, "noslash", "1"),
        Err(EditorProjectError::InvalidSettingFieldKey(_))
    ));
}

#[test]
fn set_project_setting_rejects_invalid_numeric_value() {
    let (_temp, mut state) = state_with_settings();
    assert!(matches!(
        set_project_setting_journaled(&mut state, "player/default_width", "not-a-number"),
        Err(EditorProjectError::InvalidSettingsFieldValue { .. })
    ));
}

#[test]
fn cancel_handle_starts_uncancelled_and_trips_on_cancel() {
    let handle = BuildCancelHandle::new();
    assert!(!handle.is_cancelled());
    handle.cancel();
    assert!(handle.is_cancelled());
    // Idempotent: a second cancel keeps it tripped and does not panic.
    handle.cancel();
    assert!(handle.is_cancelled());
}

#[test]
fn cancel_handle_clone_shares_state() {
    let handle = BuildCancelHandle::new();
    let clone = handle.clone();
    handle.cancel();
    // The clone observes the same atomic flag (Arc-shared), so the UI-side
    // clone tripping cancellation is seen by the worker-side handle.
    assert!(clone.is_cancelled());
}

#[test]
fn run_build_scripts_aborts_before_work_when_already_cancelled() {
    // A handle tripped before the build starts must short-circuit with the
    // distinct BuildCancelled outcome, never reaching ProjectManifest::load
    // (so a bogus project dir is fine — we should never touch it).
    let handle = BuildCancelHandle::new();
    handle.cancel();
    let params = BuildScriptsParams {
        project_dir: PathBuf::from("/this/path/does/not/exist"),
    };
    let result = run_build_scripts_blocking(&params, &handle);
    assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
}

#[test]
fn editor_script_build_uses_manifest_package_defines() {
    let manifest = ProjectManifest::from_toml(
        r#"[project]
name = "package-defines"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [
  "acacia-input",
  "acacia-rendering2d",
  "acacia-ui",
]
"#,
    )
    .unwrap();

    let defines = managed_package_defines_for_manifest(&manifest).unwrap();
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
    assert_eq!(
        msbuild_property_arg("AcaciaEnginePackageDefines", &defines),
        format!(
            "-p:AcaciaEnginePackageDefines={}",
            defines.replace('%', "%25").replace(';', "%3B")
        )
    );
}

#[test]
fn ensure_source_generator_dll_aborts_when_already_cancelled() {
    // The generator rebuild is a cancellable build stage: a handle tripped
    // before it runs must short-circuit with BuildCancelled, never shelling
    // out to dotnet. This pins it into the cooperative-cancel contract the
    // rest of run_build_scripts_blocking follows.
    let handle = BuildCancelHandle::new();
    handle.cancel();
    let result = ensure_source_generator_dll(&handle);
    assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
}

#[test]
fn ensure_source_generator_dll_targets_workspace_generator_csproj() {
    // The staleness fix hinges on rebuilding the exact csproj whose Debug
    // output the editor's Directory.Build.props references as a prebuilt
    // analyzer. Assert that path resolves to the in-tree generator project so
    // a refactor of the workspace layout can't silently sever the rebuild.
    let generator_project =
        workspace_root().join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    assert!(
        generator_project.exists(),
        "generator csproj should resolve from the workspace root: {}",
        generator_project.display()
    );
}

#[test]
fn editor_dotnet_tools_resolve_bundled_tools_without_workspace_rebuild() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dll = temp.path().join("Acacia.Engine.dll");
    let source_generator_dll = temp.path().join("Acacia.SourceGenerator.dll");
    let weaver_dll = temp.path().join("Acacia.Weaver.dll");
    std::fs::write(
        &engine_dll,
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();
    std::fs::write(&source_generator_dll, b"source-generator").unwrap();
    std::fs::write(&weaver_dll, b"weaver").unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::AppBundle,
        &[temp.path().to_path_buf()],
    )
    .expect("bundled tool directory should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::AppBundle);
    assert!(!tools.can_rebuild_workspace_projects());
    assert_eq!(tools.engine_paths.engine_dll, engine_dll);
    assert_eq!(
        tools.engine_paths.source_generator_dll.as_deref(),
        Some(source_generator_dll.as_path())
    );
    assert_eq!(
        tools.engine_paths.weaver_dll.as_deref(),
        Some(weaver_dll.as_path())
    );
}

#[test]
fn editor_dotnet_tools_workspace_source_allows_rebuild() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dll = temp.path().join("Acacia.Engine.dll");
    std::fs::write(
        &engine_dll,
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::Workspace,
        &[temp.path().to_path_buf()],
    )
    .expect("workspace engine DLL should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::Workspace);
    assert!(tools.can_rebuild_workspace_projects());
    assert_eq!(tools.engine_paths.engine_dll, engine_dll);
    assert!(tools.engine_paths.source_generator_dll.is_none());
    assert!(tools.engine_paths.weaver_dll.is_none());
}

#[test]
fn editor_dotnet_tools_explicit_engine_can_use_separate_generator_candidate() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dir = temp.path().join("engine");
    let generator_dir = temp.path().join("generator");
    let weaver_dir = temp.path().join("weaver");
    std::fs::create_dir_all(&engine_dir).unwrap();
    std::fs::create_dir_all(&generator_dir).unwrap();
    std::fs::create_dir_all(&weaver_dir).unwrap();

    let engine_dll = engine_dir.join("Acacia.Engine.dll");
    let source_generator_dll = generator_dir.join("Acacia.SourceGenerator.dll");
    let weaver_dll = weaver_dir.join("Acacia.Weaver.dll");
    std::fs::write(
        &engine_dll,
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();
    std::fs::write(&source_generator_dll, b"source-generator").unwrap();
    std::fs::write(&weaver_dll, b"weaver").unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::ExplicitEngineDir,
        &[engine_dir, generator_dir, weaver_dir],
    )
    .expect("explicit engine with separate tool dirs should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::ExplicitEngineDir);
    assert!(!tools.can_rebuild_workspace_projects());
    assert_eq!(tools.engine_paths.engine_dll, engine_dll);
    assert_eq!(
        tools.engine_paths.source_generator_dll.as_deref(),
        Some(source_generator_dll.as_path())
    );
    assert_eq!(
        tools.engine_paths.weaver_dll.as_deref(),
        Some(weaver_dll.as_path())
    );
}

#[test]
fn editor_dotnet_tools_skip_managed_engine_without_reload_bridge() {
    let temp = tempfile::tempdir().unwrap();
    let poisoned_dir = temp.path().join("poisoned");
    let editor_dir = temp.path().join("editor");
    std::fs::create_dir_all(&poisoned_dir).unwrap();
    std::fs::create_dir_all(&editor_dir).unwrap();
    std::fs::write(
        poisoned_dir.join("Acacia.Engine.dll"),
        managed_engine_test_fixture::managed_pe_fixture(
            "Acacia.Engine",
            Some(("Acacia.Engine", "RuntimeBridge")),
        ),
    )
    .unwrap();
    let editor_engine = editor_dir.join("Acacia.Engine.dll");
    std::fs::write(
        &editor_engine,
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::Workspace,
        &[poisoned_dir, editor_dir],
    )
    .expect("the editor-flavored candidate should resolve");

    assert_eq!(tools.engine_paths.engine_dll, editor_engine);
}

#[test]
fn run_cancellable_command_captures_output_when_not_cancelled() {
    // Stand-in for dotnet: `echo hi` writes to stdout and exits 0. The
    // cancellable runner must capture that output and report success, proving
    // the spawn + drain + try_wait path matches Command::output() semantics.
    let handle = BuildCancelHandle::new();
    let mut command = Command::new("echo");
    command.arg("hi");
    let output = run_cancellable_command(command, &handle, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })
    .expect("echo should run");
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hi");
}

#[test]
fn run_cancellable_command_kills_live_child_on_cancel() {
    // Stand-in for a long `dotnet build`: `sleep 30` would block for 30s if
    // not killed. Trip the handle from another thread shortly after spawn;
    // the runner must kill the child and return BuildCancelled well before
    // the sleep would have elapsed. This exercises the live-child kill seam.
    let handle = BuildCancelHandle::new();
    let canceller = handle.clone();
    let killer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        canceller.cancel();
    });

    let mut command = Command::new("sleep");
    command.arg("30");
    let start = std::time::Instant::now();
    let result = run_cancellable_command(command, &handle, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    });
    let elapsed = start.elapsed();
    killer.join().unwrap();

    assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
    // The kill must land far sooner than the 30s sleep; allow generous slack
    // for CI scheduling while still proving we did not wait out the sleep.
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "cancel did not kill the child promptly: {elapsed:?}"
    );
}

#[test]
fn create_ui_document_writes_stable_element_ids() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let path = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let markup = std::fs::read_to_string(&file).unwrap();

    assert_eq!(path, "assets/ui/hud.html");
    assert!(markup.contains("<html>"));
    assert!(markup.contains("<body>"));
    assert!(markup.contains("data-acacia-id=\"panel-root\""));
    assert!(markup.contains("data-acacia-id=\"button\""));
    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == path)
        .expect("created UI document should be registered");
    assert_eq!(asset.kind, "acacia.uicore.uidocument");
}

#[test]
fn edit_ui_document_stylesheet_field_journaled_rewrites_linked_css() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let path = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let css_file = file.parent().unwrap().join("theme.css");
    std::fs::write(&css_file, ".panel {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&file).unwrap().replace(
        "<head>",
        "<head>\n    <link rel=\"stylesheet\" href=\"theme.css\" />",
    );
    std::fs::write(&file, markup).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let operation = edit_ui_document_stylesheet_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "theme.css",
        "decl:0:0",
        "#fff",
    )
    .unwrap();

    assert!(operation.has_effect());
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );

    operation.undo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: white;\n}\n"
    );

    operation.redo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );
}

#[test]
fn edit_css_stylesheet_field_journaled_rewrites_css_asset() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let css_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(css_file.parent().unwrap()).unwrap();
    std::fs::write(&css_file, ".panel {\n  color: white;\n}\n").unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .expect("CSS asset should be imported")
        .id
        .clone();

    let operation =
        edit_css_stylesheet_field_journaled(&service, &mut state, &asset_id, "decl:0:0", "#fff")
            .unwrap();

    assert!(operation.has_effect());
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );

    operation.undo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: white;\n}\n"
    );

    operation.redo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );
}

#[test]
fn set_ui_document_style_property_journaled_rewrites_embedded_css() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let path = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let operation = set_ui_document_style_property_journaled(
        &service,
        &mut state,
        &asset_id,
        "panel-root",
        "padding",
        "16px",
    )
    .unwrap();

    assert!(operation.has_effect());
    let markup = std::fs::read_to_string(&file).unwrap();
    assert!(markup.contains("#panel-root { padding: 16px; }"));
    assert!(markup.contains("<style>"));

    operation.undo(&service).unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("#panel-root { padding: 12px; }"));
}

#[test]
fn set_ui_document_style_property_journaled_adds_missing_property_to_linked_css() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let path = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let css_file = file.parent().unwrap().join("theme.css");
    std::fs::write(&css_file, ".root {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&file).unwrap().replace(
        "</head>",
        "    <link rel=\"stylesheet\" href=\"theme.css\" />\n  </head>",
    );
    std::fs::write(&file, markup).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let operation = set_ui_document_style_property_journaled(
        &service, &mut state, &asset_id, "button", "width", "144px",
    )
    .unwrap();

    assert!(operation.has_effect());
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".root {\n  color: white;\n}\n\n#button {\n  width: 144px;\n}\n"
    );

    operation.undo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".root {\n  color: white;\n}\n"
    );
}

#[test]
fn edit_ui_document_stylesheet_field_journaled_rejects_non_css_href() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let path = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let style_file = file.parent().unwrap().join("theme.style");
    std::fs::write(&style_file, ".panel {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&file).unwrap().replace(
        "<head>",
        "<head>\n    <link rel=\"stylesheet\" href=\"theme.style\" />",
    );
    std::fs::write(&file, markup).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let error = edit_ui_document_stylesheet_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "theme.style",
        "decl:0:0",
        "#fff",
    )
    .unwrap_err();

    assert!(matches!(
        error,
        EditorProjectError::InvalidUiStylesheetHref { .. }
    ));
}

#[test]
fn opening_a_project_imported_only_for_the_client_imports_the_editor_target() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    std::fs::write(project_dir.join("assets/note.txt"), b"note").unwrap();

    // Stand in for `acacia import --role client`, which publishes a manifest
    // for the target it was asked for and for no other. The editor has never
    // seen this project.
    let client_target =
        acacia_asset::ImportTarget::standard("macos", acacia_asset::ImportRole::Client).unwrap();
    let client_service = crate::project::project_import_service_for_project_target(
        &project_dir,
        acacia_import::HostPluginRole::Client,
        &client_target,
    )
    .unwrap();
    client_service.import_all().unwrap();
    drop(client_service);
    let store = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
    assert!(
        store.manifest(&client_target).is_some(),
        "the client import must publish its own manifest"
    );
    assert!(
        store
            .manifest(&acacia_asset::ImportTarget::default())
            .is_none(),
        "a client-only import must leave the editor target unimported"
    );
    drop(store);

    let mut state = EditorState::default();
    open_project_into_state(&mut state, &project_dir).unwrap();

    let store = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
    let editor_manifest = store
        .manifest(&acacia_asset::ImportTarget::default())
        .expect("opening the project must import the editor target the editor reads from");
    let note = acacia_asset::AssetKey::project("assets/note.txt").unwrap();
    assert!(
        editor_manifest.get(&note).is_some(),
        "the healed manifest must cover the project's imported assets"
    );
    assert!(
        state
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Imported 1 asset for the editor")),
        "the self-heal must say once that it ran"
    );
}

#[test]
fn opening_a_never_imported_project_heals_it_without_reporting_a_missing_target() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("fresh-project");
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    std::fs::write(project_dir.join("assets/note.txt"), b"note").unwrap();

    let mut state = EditorState::default();
    open_project_into_state(&mut state, &project_dir).unwrap();

    let store = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
    assert!(
        store
            .manifest(&acacia_asset::ImportTarget::default())
            .is_some(),
        "a first open still has to import the target the editor reads from"
    );
    // A project nobody has imported yet was not "imported for another target",
    // and saying so on every new project is noise the user cannot act on.
    assert!(
        !state
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("only been imported for another target")),
        "a first import must not be reported as a target mismatch"
    );
}

#[test]
fn creating_a_project_does_not_report_the_editor_target_heal() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().canonicalize().unwrap().join("fresh-created");

    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    // A scaffolded project inherits the sample's import store, so the heal
    // always fires here. Saying so on every project the user creates would be
    // noise about a template they never chose a target for.
    assert!(
        !state
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("only been imported for another target")),
        "creating a project must not report the heal it always performs"
    );
}

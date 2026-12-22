use crate::managed_editor::{
    CommandDeclaration, ExtensionProvider, LoadedEditorDeclarations, ManagedEditorDeclarations, MenuItemDeclaration,
};

fn loaded(id: &str, provider: ExtensionProvider) -> LoadedEditorDeclarations {
    LoadedEditorDeclarations::from_provider(
        ManagedEditorDeclarations {
            commands: vec![CommandDeclaration {
                id: id.into(),
                display_name: id.into(),
                category: "Test".into(),
                description: String::new(),
            }],
            menu_items: vec![MenuItemDeclaration {
                path: format!("Test/{id}"),
                command_id: id.into(),
                order: 0,
            }],
            ..Default::default()
        },
        provider,
    )
}

#[test]
fn rust_metadata_never_reaches_the_managed_command_executor() {
    crate::initialize_editor_registry();
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(loaded("rust.command", ExtensionProvider::Rust))
        .unwrap();
    let error = services.execute_extension_command("rust.command").unwrap_err();
    assert!(
        matches!(
            error,
            crate::editor_services::ExtensionServiceError::MissingRustCommandHandler { .. }
        ),
        "{error}"
    );
    assert!(
        error.to_string().contains("no executable Rust command handler"),
        "{error}"
    );
    let snapshot = crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(&services);
    assert_eq!(
        snapshot.menus[0].unavailable.as_deref(),
        Some(error.to_string().as_str())
    );
    assert!(matches!(
        services.execute_extension_command("missing"),
        Err(crate::editor_services::ExtensionServiceError::CommandNotRegistered { .. })
    ));
}

#[test]
fn replacement_removes_previous_routes_and_conflicting_ids_are_rejected() {
    crate::initialize_editor_registry();
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(loaded("shared", ExtensionProvider::CoreClr))
        .unwrap();
    assert!(services.extension_command_availability("shared").is_ok());
    let mut collision = loaded("shared", ExtensionProvider::CoreClr);
    let error = collision
        .append(
            loaded("shared", ExtensionProvider::Rust),
            "managed editor",
            "Rust editor",
        )
        .unwrap_err();
    assert!(
        matches!(
            &error,
            acacia_script_manifest::editor::DeclarationError::DuplicateIdentity {
                kind: "command",
                id,
                first_producer,
                second_producer,
            } if id == "shared" && first_producer == "managed editor" && second_producer == "Rust editor"
        ),
        "{error}"
    );
    services
        .install_extensions(LoadedEditorDeclarations::default())
        .unwrap();
    assert!(matches!(
        services.execute_extension_command("shared"),
        Err(crate::editor_services::ExtensionServiceError::CommandNotRegistered { .. })
    ));
    assert!(
        crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(&services)
            .menus
            .is_empty()
    );
}

#[test]
fn an_asset_opens_in_the_lowest_ordered_window_declaring_its_data_type_and_extension() {
    crate::initialize_editor_registry();
    use crate::managed_editor::EditorWindowDeclaration;
    use acacia_editor::state::AssetEntry;
    use acacia_script_manifest::editor::EditorWindowOpens;
    let window = |id: &str, data_type: &str, extension: &str, order: i32| EditorWindowDeclaration {
        id: id.into(),
        title: id.into(),
        category: "Test".into(),
        default_dock_area: "Right".into(),
        instances: Default::default(),
        opens: vec![EditorWindowOpens {
            data_type: data_type.into(),
            extension: extension.into(),
            order,
        }],
    };
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            ManagedEditorDeclarations {
                windows: vec![
                    window("later", "Palette", "acaciadata", 2),
                    window("first", "Palette", "acaciadata", 1),
                    window("tied", "Palette", "acaciadata", 1),
                    window("other-extension", "Palette", "palette", 0),
                    window("other-type", "Other", "acaciadata", 0),
                ],
                ..Default::default()
            },
            ExtensionProvider::Rust,
        ))
        .unwrap();
    let asset = AssetEntry::new("id", "palette.acaciadata", "data", "assets/palette.acaciadata");
    assert_eq!(services.window_opening_asset(&asset), None);
    assert_eq!(
        services
            .window_opening_asset(&asset.with_data_type_name("Palette"))
            .as_deref(),
        Some("first")
    );
}

#[test]
fn unavailable_windows_report_once_per_mount_and_retry_after_reopening() {
    crate::initialize_editor_registry();
    use crate::managed_editor::EditorWindowDeclaration;
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            ManagedEditorDeclarations {
                windows: vec![EditorWindowDeclaration {
                    id: "rust.window".into(),
                    title: "Rust window".into(),
                    category: "Test".into(),
                    default_dock_area: "Right".into(),
                    instances: Default::default(),
                    opens: vec![],
                }],
                ..Default::default()
            },
            ExtensionProvider::Rust,
        ))
        .unwrap();
    services.dock().borrow_mut().open_or_select_panel("rust.window");
    let count = || services.session().borrow().snapshot().console_entries.len();
    let before = count();
    services.sync_extension_windows();
    assert_eq!(count(), before + 1);
    assert!(
        services
            .extension_window_error("rust.window")
            .unwrap()
            .contains("no executable Rust window handler")
    );
    services.sync_extension_windows();
    assert_eq!(count(), before + 1);
    services.dock().borrow_mut().float_panel("rust.window");
    services.sync_extension_windows();
    assert_eq!(count(), before + 1);
    services.dock().borrow_mut().toggle_panel("rust.window");
    services.sync_extension_windows();
    services.dock().borrow_mut().open_or_select_panel("rust.window");
    services.sync_extension_windows();
    assert_eq!(count(), before + 2);
    services
        .install_extensions(LoadedEditorDeclarations::default())
        .unwrap();
    services.sync_extension_windows();
    assert!(!services.dock().borrow().is_panel_mounted("rust.window"));
}

#[test]
fn reloading_the_extension_code_closes_a_scope_left_open() {
    crate::initialize_editor_registry();
    use acacia_editor_protocol::{EditorHostRequest, routes::api};
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    let dispatch = |request: EditorHostRequest| {
        services.dispatch(
            &acacia_editor::host::EditorHost::new(),
            crate::render_coordinator::tick::EditorSurfaceMetrics {
                world: None,
                asset_preview: None,
                game_view: None,
            },
            &request,
        )
    };
    let begun = dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Undo.BeginOperationScope")
            .with_argument("label", "Pending".into()),
    );
    assert!(begun.is_success(), "begin: {begun:?}");
    assert!(!dispatch(EditorHostRequest::new(api::EDITOR_SESSION_UNDO_UNDO)).is_success());
    let reports = || {
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.message.contains("'Pending'"))
            .count()
    };

    services
        .install_extensions(LoadedEditorDeclarations::default())
        .unwrap();
    assert_eq!(reports(), 1);
    let undo = dispatch(EditorHostRequest::new(api::EDITOR_SESSION_UNDO_UNDO));
    assert!(undo.is_success(), "undo after the reload: {undo:?}");

    services
        .install_extensions(LoadedEditorDeclarations::default())
        .unwrap();
    assert_eq!(reports(), 1);
}

#[test]
fn code_reload_waits_until_the_build_finished_event_reaches_its_session() {
    crate::initialize_editor_registry();
    use crate::builds::{BuildUpdate, PlayerBuild, PlayerBuildReport};
    use crate::managed_editor::tests::declaration_differential::{MANAGED_TEST_LOCK, managed_editor_dir};
    use crate::test_support::editor_events::Recorder;
    use acacia_editor_protocol::build::BuildResultKind;

    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    managed_editor_dir();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"reload-during-build\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Reload", project.path().display().to_string(), "Loaded");
    let services =
        crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::from_state(state));
    services.initialize_extensions(true, &|_| {}).unwrap();
    let code = Recorder::new(services.session());
    services
        .editor_events
        .connect(code.clone(), &services.session().borrow());
    let build = PlayerBuild::new(acacia_engine_packages::platform_build_target("web").unwrap(), "dev");
    services.editor_events.build_started(build.clone());
    services.deliver_editor_events();

    services.reload_extensions(None).unwrap();

    services.postprocess_player_build(PlayerBuildReport {
        build,
        result: BuildResultKind::Succeeded,
        duration: std::time::Duration::ZERO,
        errors: Vec::new(),
    });
    services.reload_extensions(None).unwrap();
    services.deliver_editor_events();
    let heard: Vec<serde_json::Value> = code
        .take()
        .iter()
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();
    let names: Vec<_> = heard
        .iter()
        .map(|json| json.get("kind").unwrap_or(&json["stage"]).as_str().unwrap())
        .collect();
    assert_eq!(names, ["buildStarted", "postprocess", "buildFinished"]);

    let mut update = BuildUpdate::default();
    update.complete_extensions(&services);
    assert!(update.declarations.is_some(), "the deferred reload runs once");
    let mut next = BuildUpdate::default();
    next.complete_extensions(&services);
    assert!(next.declarations.is_none());
    services.shutdown_with_host();
}

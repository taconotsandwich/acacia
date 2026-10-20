use crate::managed_editor::{
    CommandDeclaration, ExtensionProvider, LoadedEditorDeclarations, ManagedEditorDeclarations,
    MenuItemDeclaration,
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
    let services =
        crate::startup::tests::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(loaded("rust.command", ExtensionProvider::Rust))
        .unwrap();
    let error = services
        .execute_extension_command("rust.command")
        .unwrap_err();
    assert!(
        error.contains("no executable Rust command handler"),
        "{error}"
    );
    let snapshot =
        crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(&services);
    assert_eq!(
        snapshot.menus[0].unavailable.as_deref(),
        Some(error.as_str())
    );
    assert!(services
        .execute_extension_command("missing")
        .unwrap_err()
        .contains("not registered"));
}

#[test]
fn replacement_removes_previous_routes_and_conflicting_ids_are_rejected() {
    let services =
        crate::startup::tests::services_for_session(acacia_editor::session::EditorSession::new());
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
        .unwrap_err()
        .to_string();
    assert!(error.contains("'shared'"), "{error}");
    services
        .install_extensions(LoadedEditorDeclarations::default())
        .unwrap();
    assert!(services
        .execute_extension_command("shared")
        .unwrap_err()
        .contains("not registered"));
    assert!(
        crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(&services)
            .menus
            .is_empty()
    );
}

#[test]
fn unavailable_windows_report_once_per_mount_and_retry_after_reopening() {
    use crate::managed_editor::EditorWindowDeclaration;
    let services =
        crate::startup::tests::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            ManagedEditorDeclarations {
                windows: vec![EditorWindowDeclaration {
                    id: "rust.window".into(),
                    title: "Rust window".into(),
                    category: "Test".into(),
                    default_dock_area: "Right".into(),
                    instances: Default::default(),
                }],
                ..Default::default()
            },
            ExtensionProvider::Rust,
        ))
        .unwrap();
    services
        .dock()
        .borrow_mut()
        .open_or_select_panel("rust.window");
    let count = || services.session().borrow().snapshot().console_entries.len();
    let before = count();
    services.sync_extension_windows();
    assert_eq!(count(), before + 1);
    assert!(services
        .extension_window_error("rust.window")
        .unwrap()
        .contains("no executable Rust window handler"));
    services.sync_extension_windows();
    assert_eq!(count(), before + 1);
    services.dock().borrow_mut().float_panel("rust.window");
    services.sync_extension_windows();
    assert_eq!(count(), before + 1);
    services.dock().borrow_mut().toggle_panel("rust.window");
    services.sync_extension_windows();
    services
        .dock()
        .borrow_mut()
        .open_or_select_panel("rust.window");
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
    use acacia_editor_protocol::{routes::api, EditorHostRequest};
    let services =
        crate::startup::tests::services_for_session(acacia_editor::session::EditorSession::new());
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
        EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.BeginOperationScope")
            .with_argument("label", "Pending".into()),
    );
    assert!(begun.is_success(), "begin: {begun:?}");
    assert!(!dispatch(EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO)).is_success());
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
    let undo = dispatch(EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO));
    assert!(undo.is_success(), "undo after the reload: {undo:?}");

    services
        .install_extensions(LoadedEditorDeclarations::default())
        .unwrap();
    assert_eq!(reports(), 1);
}

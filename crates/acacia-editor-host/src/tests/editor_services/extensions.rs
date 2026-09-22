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

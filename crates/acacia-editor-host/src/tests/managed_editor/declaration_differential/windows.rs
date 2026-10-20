use super::*;

fn source(marker: &Path, generation: &str) -> String {
    include_str!("window_fixture.cs")
        .replace(
            "MARKER",
            &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
        )
        .replace("GENERATION", generation)
}

#[test]
fn registered_windows_follow_mounts_commands_reload_failure_and_shutdown() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("windows.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source(&marker, "first"));
    let services =
        crate::startup::tests::services_for_session(acacia_editor::session::EditorSession::new());
    let install = || {
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    };
    let drain = || {
        let value = std::fs::read_to_string(&marker).unwrap_or_default();
        write(&marker, "");
        value
    };
    install();
    assert_eq!(drain(), "first:startup:enable\nfirst:startup:gui\n");
    assert!(services.sync_extension_windows());
    assert!(services.dock().borrow().is_panel_mounted("startup"));
    assert!(drain().is_empty());

    services.dock().borrow_mut().open_or_select_panel("main");
    services.sync_extension_windows();
    assert_eq!(drain(), "first:main:enable\nfirst:main:gui\n");
    services.dock().borrow_mut().float_panel("main");
    services.sync_extension_windows();
    services.dock().borrow_mut().dock_floating_panel("main");
    services.sync_extension_windows();
    services
        .dock()
        .borrow_mut()
        .open_or_select_panel("inspector");
    services.sync_extension_windows();
    assert!(
        drain().is_empty(),
        "moving or hiding a tab must preserve its instance"
    );

    services.execute_extension_command("close").unwrap();
    assert!(!services.dock().borrow().is_panel_mounted("main"));
    services.sync_extension_windows();
    assert_eq!(drain(), "first:main:disable\n");
    services.execute_extension_command("open").unwrap();
    assert!(services.dock().borrow().is_panel_mounted("main"));
    services.sync_extension_windows();
    assert_eq!(drain(), "first:main:enable\nfirst:main:gui\n");
    services.dock().borrow_mut().toggle_panel("main");
    services.sync_extension_windows();
    assert_eq!(drain(), "first:main:disable\n");

    services
        .dock()
        .borrow_mut()
        .open_or_select_panel("self-close");
    services.sync_extension_windows();
    assert!(!services.dock().borrow().is_panel_mounted("self-close"));
    assert_eq!(
        drain(),
        "first:self-close:enable\nfirst:self-close:disable\n"
    );

    services.dock().borrow_mut().open_or_select_panel("failure");
    services.sync_extension_windows();
    assert!(services
        .extension_window_error("failure")
        .unwrap()
        .contains("fixture GUI failed"));
    assert!(!open_windows().unwrap().contains_key("failure"));
    assert_eq!(
        drain(),
        "first:failure:enable\nfirst:failure:gui\nfirst:failure:disable\n"
    );
    services.sync_extension_windows();
    assert!(
        drain().is_empty(),
        "a failed open must not retry every frame"
    );
    services.dock().borrow_mut().toggle_panel("failure");
    services.sync_extension_windows();
    services.dock().borrow_mut().open_or_select_panel("failure");
    services.sync_extension_windows();
    assert!(services.extension_window_error("failure").is_none());
    assert_eq!(drain(), "first:failure:enable\nfirst:failure:gui\n");
    services.dock().borrow_mut().toggle_panel("failure");
    services.sync_extension_windows();
    assert_eq!(drain(), "first:failure:disable\n");
    services.execute_extension_command("open").unwrap();
    drain();

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &source(&marker, "rejected"),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    assert!(CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), &|_| {
            Err(ManagedEditorLoadError::Project("rejected".into()))
        })
        .is_err());
    services.sync_extension_windows();
    assert!(
        drain().is_empty(),
        "a rejected candidate must run none of its code nor stop the running one"
    );
    assert!(open_windows().unwrap().contains_key("main"));

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &source(&marker, "next"),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    install();
    // The old code stops before the new code starts, and the windows open
    // across the reload reopen in the new code without a round trip.
    assert_eq!(
        drain(),
        "first:deinitialize\nfirst:main:disable\nfirst:startup:disable\nnext:startup:enable\nnext:startup:gui\nnext:main:enable\nnext:main:gui\n"
    );
    services.sync_extension_windows();
    assert!(drain().is_empty());
    assert!(services.dock().borrow().is_panel_mounted("main"));
    assert_eq!(services.dock().borrow().title_for("main"), "next main");
    shutdown_startup_session().unwrap();
    shutdown_startup_session().unwrap();
    assert_eq!(
        drain(),
        "next:deinitialize\nnext:main:disable\nnext:startup:disable\n"
    );
}

#[test]
fn open_window_documents_and_repaints_reach_their_panel_views() {
    use crate::managed_editor::presentation::{EditorDeclarationSnapshot, RegisteredWindowView};
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("windows.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source(&marker, "first"));
    let services =
        crate::startup::tests::services_for_session(acacia_editor::session::EditorSession::new());
    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services.sync_extension_windows();
    let view = |id: &str| {
        EditorDeclarationSnapshot::from_services(&services)
            .windows
            .into_iter()
            .find(|window| window.id == id)
            .unwrap()
    };
    let closed = RegisteredWindowView {
        id: "main".into(),
        ..Default::default()
    };
    assert_eq!(view("main"), closed);

    services.dock().borrow_mut().open_or_select_panel("main");
    services.sync_extension_windows();
    let instance = view("main").instance;
    assert_ne!(instance, 0);
    assert_eq!(
        view("main"),
        RegisteredWindowView {
            instance,
            document: Some("Editor/first.html".into()),
            ..closed.clone()
        }
    );
    assert_eq!(
        view("startup").document,
        None,
        "a window that loads no document presents none"
    );
    services.execute_extension_command("repaint").unwrap();
    assert_eq!(view("main").repaints, 1);

    services.dock().borrow_mut().toggle_panel("main");
    services.sync_extension_windows();
    assert_eq!(view("main"), closed);
    shutdown_startup_session().unwrap();
}

use super::*;

#[test]
fn rust_menu_shortcut_and_validation_use_the_live_command_path() {
    crate::initialize_editor_registry();
    use std::io::Write;
    let fixture = Fixture::new();
    writeln!(
        std::fs::OpenOptions::new()
            .append(true)
            .open(&fixture.source)
            .unwrap(),
        r#"
#[menu_item("Fixture/Broken")]
fn broken() {{}}
#[menu_item("Fixture/Broken", validate = true)]
fn broken_validator() -> bool {{ panic!("broken Rust validator") }}
"#
    )
    .unwrap();
    fixture.build();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project(
        "rust-editor",
        fixture.project.path().display().to_string(),
        "ready",
    );
    state.new_world("assets/worlds/main.acacia");
    let services = crate::editor_services::fixture::services_for_session(
        acacia_editor::session::EditorSession::from_state(state),
    );
    {
        let _host = services.extension_scope();
        let loaded = crate::managed_editor::load_project_startup_declarations(
            fixture.project.path(),
            None,
            None,
            None,
            &Default::default(),
            &|| services.retire_rust_editor_for_reload(),
            &crate::managed_editor::NativeLibraries::new,
        )
        .unwrap();
        services.install_extensions(loaded).unwrap();
        services.deliver_editor_events();
    }
    let selected = "menu:Fixture/Rust Selection";
    assert!(!services.extension_command_enabled(selected));
    assert!(
        services
            .execute_extension_command(selected)
            .unwrap_err()
            .contains("disabled")
    );
    let snapshot =
        crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(&services);
    let menu = snapshot
        .menus
        .iter()
        .find(|menu| menu.command_id == "menu:Fixture/Rust Command")
        .unwrap();
    assert!(menu.unavailable.is_none());
    services
        .execute_extension_command(&menu.command_id)
        .unwrap();
    let shortcut = snapshot
        .shortcuts
        .iter()
        .find(|shortcut| shortcut.command_id == "fixture.rust.shortcut")
        .unwrap();
    services
        .execute_extension_command(&shortcut.command_id)
        .unwrap();
    services
        .execute_extension_command("menu:Fixture/Rust Relay")
        .unwrap();
    {
        let _host = services.extension_scope();
        assert!(services.session().borrow_mut().create_node().is_success());
        services.deliver_editor_events();
    }
    assert!(services.extension_command_enabled(selected));
    services.execute_extension_command(selected).unwrap();
    assert_eq!(
        &fixture.calls()[2..],
        [
            "first:menu",
            "first:shortcut",
            "first:shortcut",
            "first:selection",
            "first:selectionCommand"
        ]
    );
    assert!(!services.extension_command_enabled("menu:Fixture/Broken"));
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("broken Rust validator"))
    );
    services.shutdown_with_host();
    assert!(
        services
            .execute_extension_command("menu:Fixture/Rust Command")
            .is_err()
    );
}

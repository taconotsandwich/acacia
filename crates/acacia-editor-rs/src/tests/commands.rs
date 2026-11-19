use std::{cell::RefCell, rc::Rc};

use acacia_script_rs::editor::{menu_item, shortcut};

use crate::{EditorContext, EditorPluginSession, json};

#[test]
fn section_enable_wrapper_preserves_all_component_keys_and_scripts() {
    for key in [
        "acacia.render2d.SpriteRenderer",
        "SpriteRenderer",
        "123456789",
        "Sprite Renderer",
        "script:Game.Actor",
    ] {
        let expected = key.to_string();
        let context = EditorContext::scoped(
            Rc::new(move |request| {
                let crate::native::HostRequest::Editor { api, arguments } = request else {
                    panic!("expected editor request");
                };
                assert_eq!(api, "Acacia.Editor.Inspection.Inspector.SetSectionEnabled");
                assert_eq!(arguments["node"], "actor");
                assert_eq!(arguments["section"], expected);
                assert!(arguments["enabled"].is_boolean());
                Ok(json!(null))
            }),
            Default::default(),
            None,
        );
        context.with(|| {
            context.set_section_enabled("actor", key, false).unwrap();
            context.set_section_enabled("actor", key, true).unwrap();
        });
    }
}

#[menu_item("Tools/Conditional Rust")]
fn conditional_command() {}

#[menu_item("Tools/Conditional Rust", validate = true)]
fn conditional_validator() -> bool {
    EditorContext::current()
        .unwrap()
        .invoke("fixture.enabled", json!(null))
        .unwrap()
        .as_bool()
        .unwrap()
}

#[menu_item("Tools/Panicking Rust")]
fn panicking_command() {}

#[menu_item("Tools/Panicking Rust", validate = true)]
fn panicking_validator() -> bool {
    panic!("validator failed")
}

#[menu_item("Tools/Run Rust", shortcut = "Ctrl+Alt+R")]
fn menu_command() {
    EditorContext::current()
        .unwrap()
        .invoke("fixture.command", json!({"command": "menu"}))
        .unwrap();
}

#[test]
fn validators_refresh_disable_and_report_without_duplicating_command_declarations() {
    let enabled = Rc::new(std::cell::Cell::new(false));
    let read = Rc::clone(&enabled);
    let session = EditorPluginSession::new(move |route, _| {
        assert_eq!(route, "fixture.enabled");
        Ok(json!(read.get()))
    });
    let state = session.call("disabledCommands", &json!(null)).unwrap();
    assert_eq!(
        state["disabled"],
        json!(["menu:Tools/Conditional Rust", "menu:Tools/Panicking Rust"])
    );
    assert!(
        state["failures"][0]
            .as_str()
            .unwrap()
            .contains("validator failed")
    );
    enabled.set(true);
    let state = session.call("disabledCommands", &json!(null)).unwrap();
    assert_eq!(state["disabled"], json!(["menu:Tools/Panicking Rust"]));
    let document: crate::Value = serde_json::from_str(&crate::declarations().unwrap()).unwrap();
    assert_eq!(
        document["commands"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["id"] == "menu:Tools/Conditional Rust")
            .count(),
        1
    );
    assert_eq!(
        session
            .call("hasCommand", &json!("menu:Tools/Conditional Rust"))
            .unwrap(),
        true
    );
    assert_eq!(
        session.call("hasCommand", &json!("unregistered")).unwrap(),
        false
    );
    assert!(
        session
            .call("command", &json!("unregistered"))
            .unwrap_err()
            .contains("No executable")
    );
}

#[shortcut("fixture.next", "Ctrl+Alt+N")]
fn shortcut_command() {
    EditorContext::current()
        .unwrap()
        .invoke("fixture.command", json!({"command": "shortcut"}))
        .unwrap();
}

#[test]
fn declared_menu_and_shortcut_callbacks_execute_their_commands() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&calls);
    let session = EditorPluginSession::new(move |route, arguments| {
        assert_eq!(route, "fixture.command");
        heard
            .borrow_mut()
            .push(arguments["command"].as_str().unwrap().to_owned());
        Ok(json!(null))
    });
    session
        .call("command", &json!("menu:Tools/Run Rust"))
        .unwrap();
    session.call("command", &json!("fixture.next")).unwrap();
    assert_eq!(*calls.borrow(), ["menu", "shortcut"]);
}
#[shortcut("fixture.relay", "Ctrl+Alt+L")]
fn relay_command() {
    let editor = EditorContext::current().unwrap();
    let commands = editor
        .invoke(
            "Acacia.Editor.Windows.EditorCommands.GetRegisteredCommands",
            json!({}),
        )
        .unwrap();
    assert!(
        commands
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == "fixture.next")
    );
    let found = editor
        .invoke(
            "Acacia.Editor.Windows.EditorCommands.Search",
            json!({"query": "fixture.next"}),
        )
        .unwrap();
    assert_eq!(found.as_array().unwrap().len(), 1);
    let menus = editor
        .invoke(
            "Acacia.Editor.Windows.EditorCommands.GetRegisteredMenuItems",
            json!({}),
        )
        .unwrap();
    assert!(
        menus
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == "Tools/Run Rust")
    );
    let shortcuts = editor
        .invoke(
            "Acacia.Editor.Windows.EditorCommands.GetRegisteredShortcuts",
            json!({}),
        )
        .unwrap();
    assert!(
        shortcuts
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["commandId"] == "fixture.next")
    );
    editor
        .invoke(
            "Acacia.Editor.Windows.EditorCommands.Execute",
            json!({"context": {"commandId": "fixture.next", "arguments": {}}}),
        )
        .unwrap();
}

#[test]
fn editor_context_dispatches_declared_commands_and_queries_its_registry() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&calls);
    let session = EditorPluginSession::new(move |route, arguments| {
        assert_eq!(
            route, "fixture.command",
            "A plugin-local command service reached the live host"
        );
        heard
            .borrow_mut()
            .push(arguments["command"].as_str().unwrap().to_owned());
        Ok(json!(null))
    });
    session.call("command", &json!("fixture.relay")).unwrap();
    assert_eq!(*calls.borrow(), ["shortcut"]);
}

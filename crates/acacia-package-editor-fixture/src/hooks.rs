//! The load hooks and the commands of the host's extension tests. Each logs
//! to `calls.txt`.

use acacia_editor_rs::{
    EditorContext, EditorEventKind, json, menu_item, on_code_deinitializing, on_code_initializing, on_code_loaded,
    on_code_unloading, on_exiting_edit_mode, shortcut,
};

use crate::record::{forget_revision, part, record};

#[on_code_loaded]
fn loaded() {
    record("loaded");
}

#[on_code_initializing]
fn initializing() {
    let editor = EditorContext::current().unwrap();
    let selected = editor
        .invoke("Acacia.Editor.Session.Selection.Nodes", json!({}))
        .unwrap();
    assert!(selected.is_array());
    editor
        .events
        .subscribe(EditorEventKind::SelectionChanged, |_| record("selection"))
        .unwrap();
    record("initialized");
}

#[on_exiting_edit_mode]
fn exiting_edit_mode() {
    record("exitingEditMode");
}

#[on_code_deinitializing]
fn deinitializing() {
    record("deinitializing");
}

#[on_code_unloading]
fn unloading() {
    record("unloading");
    forget_revision();
}

#[menu_item("Fixture/Rust Command", shortcut = "Ctrl+Alt+R")]
fn menu() {
    record("menu");
}

#[shortcut("fixture.rust.shortcut", "Ctrl+Alt+N")]
fn next() {
    record("shortcut");
}

#[menu_item("Fixture/Rust Relay")]
fn relay() {
    let editor = EditorContext::current().unwrap();
    let commands = editor
        .invoke("Acacia.Editor.Window.Commands.GetRegisteredCommands", json!({}))
        .unwrap();
    assert!(
        commands
            .as_array()
            .unwrap()
            .iter()
            .any(|command| command["id"] == "fixture.rust.shortcut")
    );
    editor
        .invoke(
            "Acacia.Editor.Window.Commands.Execute",
            json!({"commandId": "fixture.rust.shortcut"}),
        )
        .unwrap();
}

#[menu_item("Fixture/Rust Selection")]
fn selection_command() {
    record("selectionCommand");
}

#[menu_item("Fixture/Rust Selection", validate = true)]
fn selection_validator() -> bool {
    !EditorContext::current()
        .unwrap()
        .invoke("Acacia.Editor.Session.Selection.Nodes", json!({}))
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty()
}

#[menu_item("Fixture/Broken")]
fn broken() {}

/// Panics while the `commands` part is on.
#[menu_item("Fixture/Broken", validate = true)]
fn broken_validator() -> bool {
    if part("commands") {
        panic!("broken Rust validator");
    }
    true
}

use std::io::Write;

use acacia_editor_rs::{EditorContext, EditorEventKind, json};
use acacia_script_rs::script::{editor::menu_item, editor::shortcut, editor::on_code_loaded, editor::on_code_initializing, editor::on_code_deinitializing, editor::on_code_unloading, editor::on_exiting_edit_mode};

fn record(name: &str) {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(__LOG_PATH__).unwrap();
    // One write per line, so lines appended from other threads never interleave.
    file.write_all(format!("__REVISION__:{name}\n").as_bytes()).unwrap();
}

#[on_code_loaded]
fn loaded() { record("loaded"); }

#[on_code_initializing]
fn initializing() {
    let editor = EditorContext::current().unwrap();
    let selected = editor.invoke("Acacia.Editor.World.Selection.Nodes", json!({})).unwrap();
    assert!(selected.is_array());
    editor.events.subscribe(EditorEventKind::SelectionChanged, |_| record("selection")).unwrap();
    record("initialized");
}

#[on_exiting_edit_mode]
fn exiting_edit_mode() { record("exitingEditMode"); }

#[on_code_deinitializing]
fn deinitializing() { record("deinitializing"); }

#[on_code_unloading]
fn unloading() { record("unloading"); }

#[menu_item("Fixture/Rust Command", shortcut = "Ctrl+Alt+R")]
fn menu() { record("menu"); }

#[shortcut("fixture.rust.shortcut", "Ctrl+Alt+N")]
fn next() { record("shortcut"); }

#[menu_item("Fixture/Rust Relay")]
fn relay() {
    let editor = EditorContext::current().unwrap();
    let commands = editor.invoke("Acacia.Editor.Windows.EditorCommands.GetRegisteredCommands", json!({})).unwrap();
    assert!(commands.as_array().unwrap().iter().any(|command| command["id"] == "fixture.rust.shortcut"));
    editor.invoke("Acacia.Editor.Windows.EditorCommands.Execute", json!({"commandId": "fixture.rust.shortcut"})).unwrap();
}

#[menu_item("Fixture/Rust Selection")]
fn selection_command() { record("selectionCommand"); }

#[menu_item("Fixture/Rust Selection", validate = true)]
fn selection_validator() -> bool {
    !EditorContext::current().unwrap()
        .invoke("Acacia.Editor.World.Selection.Nodes", json!({})).unwrap()
        .as_array().unwrap().is_empty()
}

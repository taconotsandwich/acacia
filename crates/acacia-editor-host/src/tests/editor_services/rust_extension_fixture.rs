use std::io::Write;

use acacia_editor_rs::{EditorContext, EditorEventKind, json};
use acacia_script_rs::editor::{on_code_loaded, on_code_initializing, on_code_deinitializing, on_code_unloading, on_exiting_edit_mode};

fn record(name: &str) {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(__LOG_PATH__).unwrap();
    writeln!(file, "__REVISION__:{name}").unwrap();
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

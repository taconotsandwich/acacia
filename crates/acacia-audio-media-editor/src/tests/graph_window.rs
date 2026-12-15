//! What the window's buttons say when there is no editor to ask.

use super::set_selected_clip;

#[test]
fn setting_a_clip_with_no_editor_says_why_it_did_nothing() {
    assert_eq!(
        set_selected_clip("assets/hit.wav"),
        Err("The editor context is unavailable on this thread".to_owned())
    );
}

#[test]
fn show_updates_status_elements_and_propagates_refusal() {
    use acacia_editor_rs::ui::{UIEventId, UIEventPhase};
    use acacia_editor_rs::{Value, json};

    use crate::editor::Editor;

    let editor = Editor::new(|route, _| Err(format!("No route '{route}'"))).with_panel_window();
    let window = "acacia-audio.graph";
    editor.call("windowOpen", json!(window));
    editor.call("windowVisibility", json!([window]));
    editor.call("windowPresent", json!({ window: 2 }));
    editor.act(
        window,
        &[(UIEventId::Click.at(UIEventPhase::End), "graph-audition-stop")],
    );
    assert_eq!(editor.shown("graph-status").as_deref(), Some(""));

    editor.refuse_text(Some("graph-status"));
    editor.act(
        window,
        &[(UIEventId::Click.at(UIEventPhase::End), "graph-audition-stop")],
    );
    let snapshot = editor.call("windowSnapshot", Value::Null);
    assert!(
        !snapshot["failures"].as_array().unwrap().is_empty(),
        "show surfaces set_text error"
    );
}

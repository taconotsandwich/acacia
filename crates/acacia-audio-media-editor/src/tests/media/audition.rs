//! The Clip Audition window as an editor runs it: opened, presented on a
//! canvas, and updated.

use acacia_editor_rs::json;

use super::NO_CLIP;
use crate::editor::Editor;

const WINDOW: &str = "acacia-audio.clip-audition";

/// The first update writes every binding that differs from the blank document,
/// so with no clip open the window says how to open one.
#[test]
fn an_update_with_no_clip_says_how_to_open_one() {
    let editor = Editor::new(|route, _| Err(format!("No route '{route}' in this editor"))).with_panel_window();
    editor.call("windowOpen", json!(WINDOW));
    editor.call("windowPresent", json!({ WINDOW: 2 }));
    editor.call("windowVisibility", json!([WINDOW]));
    // The first update of a window that shows sets when the next one is due.
    editor.call("windowUpdate", json!(0.0));
    editor.call("windowUpdate", json!(1.0e9));
    assert_eq!(editor.bound("audition-clip").as_deref(), Some(NO_CLIP));
    assert_eq!(editor.bound("audition-quality-shown").as_deref(), Some("Balanced"));
}

#[test]
fn bindings_show_writes_bindings_and_rejects_retired_gui() {
    use crate::editor::with_panel_gui;
    use crate::media::controls::Bindings;

    let editor = Editor::new(|route, _| Err(format!("No route '{route}'"))).with_panel_window();
    let retired = editor.inside(|| {
        with_panel_gui(|gui| {
            Bindings::default()
                .show(gui, [("audition-clip", "clip.wav".to_owned())])
                .unwrap();
            gui.clone()
        })
    });
    assert_eq!(editor.bound("audition-clip").as_deref(), Some("clip.wav"));

    editor.call("windowRetire", json!("tests.audio-editor.panel"));
    let result = Bindings::default().show(&retired, [("audition-clip", "next.wav".to_owned())]);
    assert!(result.is_err(), "Bindings::show propagates retired GUI error");
}

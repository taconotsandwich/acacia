//! Virtual behaviour and its threshold through the panel, into a real document.

use super::*;

const BEHAVIOR: &str = "virtual-behavior";

#[test]
fn virtual_behaviour_and_its_threshold_save_and_clear() {
    let _turn = managed_session_turn();
    let mut editor = open_event(BEHAVIOR);
    editor.settle("the panel reads the event", |editor| {
        !editor.shown(BEHAVIOR).is_empty()
    });

    editor.click("virtual-kill");
    editor.settle("the behaviour changes", |editor| {
        editor.shown(BEHAVIOR) == "stop for good"
    });
    editor.type_into("virtual-threshold", "-48.5");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(
        saved.starts_with("# Footsteps on every surface.\n"),
        "{saved}"
    );
    for part in ["behavior = \"kill\"", "volume_threshold_db = -48.5"] {
        assert!(saved.contains(part), "{part} in {saved}");
    }

    editor.type_into("virtual-threshold", "");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let cleared = editor.disk(EVENT_PATH);
    assert!(!cleared.contains("volume_threshold_db"), "{cleared}");
    assert!(cleared.contains("behavior = \"kill\""), "{cleared}");
    editor.stop();
}

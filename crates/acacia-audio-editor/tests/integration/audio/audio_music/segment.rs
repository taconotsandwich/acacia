//! The segment panel in the real editor: a cue typed on the local grid reaches
//! the file in seconds, beside the grid it was counted on.

use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::managed_session_turn;

const SAVE: &str = "audio-doc-save";
const ENTRY: &str = "segment-entry";
const EXIT: &str = "segment-exit";
const BPM: &str = "segment-bpm";
const GRID_ON: &str = "segment-grid-on";
const GRID_OFF: &str = "segment-grid-off";
const GRID: &str = "segment-grid";
const HEADER: &str = "# Footsteps on every surface.\n";

#[test]
fn a_cue_typed_on_the_local_grid_reaches_the_file_in_seconds() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.open_asset(EVENT_PATH);
    editor.open_panel(ENTRY);

    // Bars wait for a grid to count them on, and nothing is written meanwhile.
    let seed = editor.disk(EVENT_PATH);
    editor.type_into(EXIT, "bar 2");
    editor.settle_diagnostic("local grid");
    assert_eq!(editor.disk(EVENT_PATH), seed);

    editor.click(GRID_ON);
    editor.settle_status("Unsaved changes");
    editor.type_into(BPM, "240");
    editor.settle("the grid reads its bar", |editor| {
        editor.shown(GRID).contains("a bar 1.0000 s")
    });
    editor.type_into(EXIT, "bar 2");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with(HEADER), "{saved}");
    for part in [
        "clip = \"project://assets/step.wav\"",
        "bpm = 240",
        "exit_seconds = 1",
    ] {
        assert!(saved.contains(part), "{part} in {saved}");
    }

    // The cue stays where it was heard when the grid goes.
    editor.click(GRID_OFF);
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with(HEADER), "{saved}");
    assert!(!saved.contains("bpm"), "{saved}");
    assert!(saved.contains("exit_seconds = 1"), "{saved}");
    editor.stop();
}

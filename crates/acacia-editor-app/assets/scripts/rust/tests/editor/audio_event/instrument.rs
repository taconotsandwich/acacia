//! The instrument panel over a real document, its window and its routes.

use super::*;

const CLIPS: &str = "instrument-clips";
const KIND: &str = "instrument-kind";
const DEPENDENCIES: &str = "instrument-dependencies";
const STEP: &str = "project://assets/step.wav";
const MISSING: &str = "project://assets/missing.wav";

#[test]
fn the_instrument_panel_authors_a_multi_and_refuses_a_missing_clip() {
    let _turn = managed_session_turn();
    let mut editor = open_event(KIND);
    editor.settle("the panel presents the instrument", |editor| {
        editor.shown(KIND) == "single" && editor.shown(CLIPS) == STEP
    });

    editor.click("instrument-kind-multi");
    editor.settle("the kind changes", |editor| editor.shown(KIND) == "multi");
    editor.click("instrument-selection-sequential");
    editor.settle("the selection shows", |editor| {
        editor.shown("instrument-selection") == "sequential"
    });
    editor.type_into("instrument-fade-in", "0.25 s_curve");
    editor.type_into("instrument-sends", "2=0.5, pre");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(
        saved.starts_with("# Footsteps on every surface.\n"),
        "{saved}"
    );
    for part in [
        "type = \"multi\"",
        "selection = \"sequential\"",
        "seconds = 0.25",
        "shape = \"s_curve\"",
        "level = 0.5",
        "tap = \"PreFader\"",
        STEP,
    ] {
        assert!(saved.contains(part), "{part} in {saved}");
    }

    // A missing clip shows in the dependencies, and does not save.
    editor.type_into(CLIPS, &format!("{STEP}\n{MISSING}"));
    let marked = format!("{MISSING} (missing)");
    editor.settle("the dependency is marked", |editor| {
        let rows = editor.shown(DEPENDENCIES);
        rows.contains(&marked) && rows.contains(STEP)
    });
    editor.click(SAVE);
    editor.settle_diagnostic("missing.wav");
    assert_eq!(editor.disk(EVENT_PATH), saved);

    // A row that does not read reports, and the document keeps the last good text.
    editor.type_into("instrument-fade-in", "soon");
    editor.settle_diagnostic("not a number");

    // Undo drops the draft, and the panel shows what the file holds.
    editor.click(UNDO);
    editor.settle("the draft is dropped", |editor| editor.shown(CLIPS) == STEP);
    assert_eq!(editor.shown(DIAGNOSTICS), "");
    editor.click(UNDO);
    editor.settle("undo takes the save back", |editor| {
        editor.shown(KIND) == "single"
    });
    editor.settle("the file holds the event as it was", |editor| {
        !editor.disk(EVENT_PATH).contains("multi")
    });
    editor.stop();
}

#[test]
fn the_instrument_panel_shows_what_it_cannot_edit_and_leaves_it_alone() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    let dialogue = "# Hand-kept.\ntype = \"acacia.audio.audioevent\"\nname = \"lines\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"dialogue\"\narguments = []\nentries = []\n";
    editor.write_project_file(EVENT_PATH, dialogue);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(KIND);
    editor.settle("the panel names the instrument", |editor| {
        editor.shown(KIND) == "dialogue" && editor.shown("instrument-note").contains("read-only")
    });
    editor.click("instrument-kind-single");
    editor.settle_diagnostic("read-only");
    assert_eq!(editor.shown(KIND), "dialogue");
    assert_eq!(editor.shown(STATUS), "Saved");
    assert_eq!(editor.disk(EVENT_PATH), dialogue);
    editor.stop();
}

//! The instruments that hold no voices, over a real document and its checks,
//! and the programmer's audition through the panel.

use super::*;

const KIND: &str = "instrument-kind";
const RESTRICTION: &str = "instrument-restriction";
const PROGRAMMER_STATUS: &str = "programmer-status";
const OWN: &str = "project://assets/audio/footstep.acaciadata";
const SNAPSHOT: &str = "project://assets/audio/underwater.acaciadata";

#[test]
fn a_snapshot_saves_and_a_nested_instrument_will_not_nest_its_own_document() {
    let _turn = managed_session_turn();
    let mut editor = open_event(KIND);
    editor.settle("the panel presents the instrument", |editor| {
        editor.shown(KIND) == "single"
    });

    editor.click("instrument-kind-snapshot");
    editor.settle("the kind changes", |editor| {
        editor.shown(KIND) == "snapshot" && editor.shown(RESTRICTION).contains("no voices")
    });
    editor.type_into("snapshot-reference", SNAPSHOT);
    editor.type_into("snapshot-duration", "2.5");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(
        saved.starts_with("# Footsteps on every surface.\n"),
        "{saved}"
    );
    for part in ["type = \"snapshot\"", SNAPSHOT, "duration_seconds = 2.5"] {
        assert!(saved.contains(part), "{part} in {saved}");
    }

    editor.click("instrument-kind-nested");
    editor.settle("the kind changes", |editor| {
        editor.shown(KIND) == "nested" && editor.shown(RESTRICTION).contains("never itself")
    });
    editor.type_into("nested-event", OWN);
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_diagnostic("event reference cycle");
    assert_eq!(
        editor.disk(EVENT_PATH),
        saved,
        "a refused save writes nothing"
    );
    editor.stop();
}

#[test]
fn a_programmer_audition_says_nothing_answered_and_stops_with_its_panel() {
    let _turn = managed_session_turn();
    let mut editor = open_event(KIND);
    editor.settle("the panel presents the instrument", |editor| {
        editor.shown(KIND) == "single"
    });
    editor.click("instrument-kind-programmer");
    editor.settle("the kind changes", |editor| {
        editor.shown(KIND) == "programmer" && editor.shown(RESTRICTION).contains("answered")
    });

    editor.click("programmer-preview");
    editor.settle("the request goes unanswered", |editor| {
        editor.shown(PROGRAMMER_STATUS).contains("nothing answered")
    });
    editor.click("programmer-stop");
    editor.settle("the audition stops", |editor| {
        editor.shown(PROGRAMMER_STATUS) == "Stopped."
    });

    // Leaving the panel with an audition running ends it, and coming back finds
    // the panel as it began.
    editor.click("programmer-preview");
    editor.settle("the request goes unanswered", |editor| {
        editor.shown(PROGRAMMER_STATUS).contains("nothing answered")
    });
    editor.choose_panel("General");
    editor.settle("the panel is gone", |editor| !editor.has(KIND));
    editor.open_panel(KIND);
    editor.settle("nothing runs", |editor| {
        editor.shown(PROGRAMMER_STATUS).is_empty()
    });
    editor.stop();
}

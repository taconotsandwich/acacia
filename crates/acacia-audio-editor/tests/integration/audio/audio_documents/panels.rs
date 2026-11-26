//! The package window's own panels, over the same documents as the source.

use super::*;

#[test]
fn the_event_panel_edits_fields_through_the_document() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);
    editor.open_asset(EVENT_PATH);
    editor.settle("the panel presents the event", |editor| {
        editor.shown("event-bus") == "Master"
            && editor.shown("event-clip") == "project://assets/step.wav"
            && editor.shown("event-priority") == "128"
    });

    editor.type_into("event-priority", "999");
    editor.settle_diagnostic("not a priority");
    assert_eq!(editor.disk(EVENT_PATH), EVENT);

    editor.type_into("event-priority", "200");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.contains("priority = 200"));
    assert!(saved.contains("# Footsteps on every surface."), "{saved}");

    // A bus the mixer does not declare still imports, so it saves and warns.
    editor.type_into("event-bus", "Nowhere");
    editor.click(SAVE);
    editor.settle_diagnostic("Nowhere");
    editor.settle_status("Saved");
    assert!(editor.disk(EVENT_PATH).contains("bus = \"Nowhere\""));

    // A clip that does not exist does not save.
    let before = editor.disk(EVENT_PATH);
    editor.type_into("event-clip", "project://assets/missing.wav");
    editor.click(SAVE);
    editor.settle_diagnostic("missing.wav");
    assert_eq!(editor.disk(EVENT_PATH), before);

    // The unsaved edit is the first thing undo takes, then the saves.
    editor.click(UNDO);
    editor.settle("undo drops the unsaved clip", |editor| {
        editor.shown("event-clip") == "project://assets/step.wav"
    });
    assert_eq!(editor.shown(DIAGNOSTICS), "");
    editor.click(UNDO);
    editor.settle("undo takes the bus back", |editor| {
        editor.shown("event-bus") == "Master"
    });
    assert!(editor.disk(EVENT_PATH).contains("bus = \"Master\""));
    editor.click(REDO);
    editor.settle("redo brings the bus forward", |editor| {
        editor.shown("event-bus") == "Nowhere"
    });
    editor.stop();
}

#[test]
fn the_snapshot_panel_edits_bus_volumes_through_the_document() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);
    editor.open_asset(SNAPSHOT_PATH);
    editor.settle("the panel presents the snapshot", |editor| {
        editor.shown("snapshot-bus-volumes") == "Music=-12"
    });

    editor.type_into("snapshot-bus-volumes", "Music");
    editor.settle_diagnostic("not bus=volume");
    assert_eq!(editor.disk(SNAPSHOT_PATH), SNAPSHOT);

    editor.type_into("snapshot-bus-volumes", "Music=-6, Stems=-3");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(SNAPSHOT_PATH);
    assert!(saved.contains("-6") && saved.contains("Stems"), "{saved}");

    editor.click(UNDO);
    editor.settle("undo re-presents the volumes", |editor| {
        editor.shown("snapshot-bus-volumes") == "Music=-12"
    });
    assert_eq!(editor.disk(SNAPSHOT_PATH), SNAPSHOT);
    editor.stop();
}

#[test]
fn an_unsaved_edit_holds_its_document_open() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);
    editor.open_asset(EVENT_PATH);
    editor.show_source();
    editor.settle_source(EVENT);
    let edit = EVENT.replace("priority = 128", "priority = 1");
    editor.type_into(SOURCE, &edit);
    editor.settle_status("Unsaved changes");

    editor.open_asset(SNAPSHOT_PATH);
    editor.settle_diagnostic("Save or undo the unsaved edit");
    assert_eq!(editor.shown(SOURCE), edit);

    editor.click(CLOSE);
    editor.settle_diagnostic("Save or undo the unsaved edit");
    assert_eq!(editor.shown(SOURCE), edit);

    editor.click(REDO);
    editor.settle_diagnostic("before redoing");
    assert_eq!(editor.shown(SOURCE), edit);

    editor.click(UNDO);
    editor.settle_source(EVENT);
    editor.settle_status("Saved");
    editor.open_asset(SNAPSHOT_PATH);
    editor.settle("the other document opens", |editor| {
        editor.has("snapshot-bus-volumes")
    });
    editor.stop();
}

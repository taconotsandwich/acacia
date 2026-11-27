//! The flow both backends share. Every step reads the file on disk as well as
//! the window, because the file is the document.

use super::*;

/// Edit the source that is showing from `from` to `to`, save it, close and
/// reopen the document, undo the save, and redo it.
fn edit_save_reopen_undo_redo(editor: &mut Documents, path: &str, from: &str, to: &str) {
    let before = editor.disk(path);
    editor.settle_source(&before);
    let after = before.replace(from, to);
    assert_ne!(before, after, "{path} holds {from}");

    editor.type_into(SOURCE, &after);
    editor.settle_status("Unsaved changes");
    assert_eq!(editor.disk(path), before, "an unsaved edit stays off disk");

    editor.click(SAVE);
    editor.settle_status("Saved");
    assert_eq!(editor.disk(path), after, "the save reaches {path}");

    editor.close();
    editor.open_asset(path);
    editor.show_source();
    editor.settle_source(&after);

    editor.click(UNDO);
    editor.settle_source(&before);
    assert_eq!(editor.disk(path), before, "undo restores {path}");

    editor.click(REDO);
    editor.settle_source(&after);
    assert_eq!(editor.disk(path), after, "redo reapplies {path}");
}

fn each_document_type_round_trips(backend: Backend) {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(backend);

    for (hub, name, header) in [
        ("audio-new-event", "hit", "acacia.audio.audioevent"),
        ("audio-new-snapshot", "quiet", "acacia.audio.audiosnapshot"),
    ] {
        let path = format!("assets/audio/{name}.acaciadata");
        editor.type_into("audio-new-name", name);
        editor.click(hub);
        editor.settle("the hub creates the document", |editor| {
            editor.file(&path).exists() && !editor.shown(STATUS).is_empty()
        });
        assert!(editor.disk(&path).contains(header));
        editor.show_source();
        let template = editor.disk(&path);
        edit_save_reopen_undo_redo(&mut editor, &path, "priority = 128", "priority = 200");
        let edited = editor.disk(&path);

        // The history reaches back past the edit to the creation. The window
        // says the document is gone and stays usable, and redo brings it back.
        editor.click(UNDO);
        editor.settle_source(&template);
        editor.click(UNDO);
        editor.settle("undo removes the created file", |editor| {
            !editor.file(&path).exists() && !editor.shown(DIAGNOSTICS).is_empty()
        });
        editor.click(REDO);
        editor.settle_source(&template);
        assert_eq!(editor.disk(&path), template, "redo restores the new file");
        editor.click(REDO);
        editor.settle_source(&edited);
        assert_eq!(editor.disk(&path), edited);
        editor.close();
    }

    for (path, from, to) in [
        (EVENT_PATH, "priority = 128", "priority = 90"),
        (SNAPSHOT_PATH, "priority = 3", "priority = 9"),
        (
            STATE_GROUP_PATH,
            "default_state = \"calm\"",
            "default_state = \"alert\"",
        ),
        (MATERIAL_PATH, "0.3", "0.4"),
        (PROFILE_PATH, "quality = 0.75", "quality = 0.5"),
    ] {
        editor.open_asset(path);
        editor.show_source();
        edit_save_reopen_undo_redo(&mut editor, path, from, to);
        editor.close();
    }
    editor.stop();
}

fn invalid_documents_produce_diagnostics_and_leave_the_file(backend: Backend) {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(backend);

    editor.open_asset(EVENT_PATH);
    editor.show_source();
    editor.settle_source(EVENT);
    let missing = EVENT.replace("assets/step.wav", "assets/missing.wav");
    editor.type_into(SOURCE, &missing);
    editor.click(SAVE);
    editor.settle_diagnostic("missing.wav");
    assert_eq!(editor.shown(STATUS), "Unsaved changes");
    assert_eq!(
        editor.disk(EVENT_PATH),
        EVENT,
        "a bad reference never lands"
    );

    editor.type_into(SOURCE, "this = is = not a document");
    editor.click(SAVE);
    editor.settle("an undecodable document is refused", |editor| {
        !editor.shown(DIAGNOSTICS).is_empty()
    });
    assert_eq!(editor.disk(EVENT_PATH), EVENT);

    // The window is still usable: a valid edit saves.
    let valid = EVENT.replace("priority = 128", "priority = 12");
    editor.type_into(SOURCE, &valid);
    editor.click(SAVE);
    editor.settle_status("Saved");
    assert_eq!(editor.shown(DIAGNOSTICS), "");
    assert_eq!(editor.disk(EVENT_PATH), valid);
    editor.close();

    editor.open_asset(STATE_GROUP_PATH);
    editor.show_source();
    editor.settle_source(STATE_GROUP);
    let dangling = STATE_GROUP.replace("audio/underwater", "audio/gone");
    editor.type_into(SOURCE, &dangling);
    editor.click(SAVE);
    editor.settle_diagnostic("gone");
    assert_eq!(editor.disk(STATE_GROUP_PATH), STATE_GROUP);
    editor.stop();
}

fn edits_outside_the_editor_are_not_overwritten(backend: Backend) {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(backend);

    editor.open_asset(SNAPSHOT_PATH);
    editor.show_source();
    editor.settle_source(SNAPSHOT);
    let mine = SNAPSHOT.replace("priority = 3", "priority = 4");
    let theirs = SNAPSHOT.replace("priority = 3", "priority = 5");
    editor.type_into(SOURCE, &mine);
    editor.settle_status("Unsaved changes");
    editor.write_outside(SNAPSHOT_PATH, &theirs);

    editor.click(SAVE);
    editor.settle_status("Conflict");
    editor.settle_diagnostic("changed outside");
    assert_eq!(
        editor.disk(SNAPSHOT_PATH),
        theirs,
        "the outside edit stands"
    );
    assert_eq!(editor.shown(SOURCE), mine, "the unsaved edit stands too");

    // A second try does not get through either.
    editor.click(SAVE);
    assert_eq!(editor.disk(SNAPSHOT_PATH), theirs);

    editor.click(RELOAD);
    editor.settle_source(&theirs);
    editor.settle_status("Saved");
    assert_eq!(editor.shown(DIAGNOSTICS), "");

    // Having reloaded, the document saves from the outside edit on.
    let next = theirs.replace("priority = 5", "priority = 6");
    editor.type_into(SOURCE, &next);
    editor.click(SAVE);
    editor.settle_status("Saved");
    assert_eq!(editor.disk(SNAPSHOT_PATH), next);
    editor.stop();
}

#[test]
fn managed_each_document_type_round_trips() {
    each_document_type_round_trips(Backend::CoreClr);
}

#[test]
fn rust_each_document_type_round_trips() {
    each_document_type_round_trips(Backend::Rust);
}

#[test]
fn managed_invalid_documents_produce_diagnostics_and_leave_the_file() {
    invalid_documents_produce_diagnostics_and_leave_the_file(Backend::CoreClr);
}

#[test]
fn rust_invalid_documents_produce_diagnostics_and_leave_the_file() {
    invalid_documents_produce_diagnostics_and_leave_the_file(Backend::Rust);
}

#[test]
fn managed_edits_outside_the_editor_are_not_overwritten() {
    edits_outside_the_editor_are_not_overwritten(Backend::CoreClr);
}

#[test]
fn rust_edits_outside_the_editor_are_not_overwritten() {
    edits_outside_the_editor_are_not_overwritten(Backend::Rust);
}

//! The stinger panel in the real editor: rows typed into it reach the file on the
//! table the instrument holds, come back on reopening, undo as one step, and what
//! the project does not back is reported where the author is looking.

use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::managed_session_turn;
use acacia_ui_mount::{UiDocumentStore, presentation_visible};

const SAVE: &str = "audio-doc-save";
const UNDO: &str = "audio-doc-undo";
const REDO: &str = "audio-doc-redo";
const CLOSE: &str = "audio-doc-close";
const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const ROWS: &str = "stinger-rows";
const NOTE: &str = "stinger-note";
const FIELDS: &str = "stinger-part-fields";
const FOOTSTEP_COMMENT: &str = "# Footsteps on every surface.\n";

const HIT_PATH: &str = "assets/audio/hit.acaciadata";
const HIT: &str = "project://assets/audio/hit.acaciadata";
const RUNNER_PATH: &str = "assets/audio/runner.acaciadata";
const SCORE_PATH: &str = "assets/audio/score.acaciadata";
const MOODS_PATH: &str = "assets/audio/moods.acaciadata";
const GROUND_PATH: &str = "assets/audio/ground.acaciadata";

const HEADER: &str = "type = \"acacia.audio.audioevent\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n";
const STEP: &str = "\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";
const FOOTSTEP: &str = "project://assets/audio/footstep.acaciadata";

fn hit() -> String {
    format!("name = \"hit\"\n{HEADER}{STEP}")
}

/// The one document that names a trigger before the author types anything.
fn runner() -> String {
    format!(
        "name = \"runner\"\n{HEADER}{STEP}\n[[timeline.stingers.entries]]\ntrigger = \"known\"\nevent = \"{HIT}\"\n"
    )
}

fn score() -> String {
    format!(
        "# The score, by hand.\nname = \"score\"\n{HEADER}\n[instrument]\ntype = \"playlist\"\n\n[instrument.root]\ntype = \"segment\"\nevent = \"{FOOTSTEP}\"\nloop_count = 0\n"
    )
}

fn moods() -> String {
    format!(
        "# The moods, by hand.\nname = \"moods\"\n{HEADER}\n[[parameters]]\nname = \"mood\"\nkind = {{ type = \"labeled\", labels = [\"calm\"], default = 0 }}\n\n[instrument]\ntype = \"music_switch\"\nparameter = \"mood\"\n\n[[instrument.cases]]\nlabel = \"calm\"\nevent = \"{FOOTSTEP}\"\n\n[[instrument.rules]]\nfrom = {{ type = \"any\" }}\nto = {{ type = \"any\" }}\nsync = {{ type = \"next_bar\" }}\n"
    )
}

fn ground() -> String {
    format!(
        "name = \"ground\"\n{HEADER}\n[[parameters]]\nname = \"surface\"\nkind = {{ type = \"labeled\", labels = [\"grass\"], default = 0 }}\n\n[instrument]\ntype = \"switch\"\nparameter = \"surface\"\n\n[[instrument.cases]]\nlabel = \"grass\"\nevent = \"{FOOTSTEP}\"\n"
    )
}

fn project() -> Documents {
    Documents::package_window(AUDIO_WINDOW, |session| {
        for (path, text) in [
            (HIT_PATH, hit()),
            (RUNNER_PATH, runner()),
            (SCORE_PATH, score()),
            (MOODS_PATH, moods()),
            (GROUND_PATH, ground()),
        ] {
            let (result, _) = session.write_asset_bytes(path, text.as_bytes(), "Add document");
            assert!(result.is_success(), "{path}: {result:?}");
        }
    })
}

fn open(editor: &mut Documents, path: &str) {
    editor.open_asset(path);
    editor.open_panel(ROWS);
    editor.settle("the panel presents", |editor| {
        !editor.shown(NOTE).is_empty()
    });
}

fn close(editor: &mut Documents) {
    editor.click(CLOSE);
    editor.settle("the document closes", |editor| {
        editor.shown(STATUS).is_empty()
    });
}

fn label(editor: &Documents) -> String {
    editor.thread.handle().read().snapshot.undo_label.clone()
}

fn visible(editor: &Documents, id: &str) -> bool {
    let canvas = editor.canvas(id).unwrap();
    let store = editor.app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    presentation_visible(document, document.element_handle(id).unwrap()).unwrap_or(false)
}

#[test]
fn stingers_typed_in_the_panel_round_trip_and_undo_as_one_step() {
    let _turn = managed_session_turn();
    let mut editor = project();
    open(&mut editor, EVENT_PATH);
    let seed = editor.disk(EVENT_PATH);
    assert_eq!(editor.shown(ROWS), "");
    assert!(visible(&editor, FIELDS));
    assert!(
        editor.shown(NOTE).contains("timeline.stingers"),
        "{}",
        editor.shown(NOTE)
    );

    // An invalid edit shows the runtime's reason and writes nothing.
    editor.type_into(ROWS, "known without an arrow");
    editor.settle_diagnostic("<trigger> -> <event>");
    editor.type_into(ROWS, &format!("known -> {HIT}, dont_repeat=-1"));
    editor.settle_diagnostic("must be finite and non-negative");
    editor.type_into(ROWS, &format!("known -> {HIT}\nknown -> {FOOTSTEP}"));
    editor.settle_diagnostic("must be unique in the table");
    assert_eq!(editor.disk(EVENT_PATH), seed);

    let rows = format!(
        "known -> {HIT}, sync=next_bar, dont_repeat=0.5\nriser -> {HIT}, sync=next_cue drop"
    );
    editor.type_into(ROWS, &rows);
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with(FOOTSTEP_COMMENT), "{saved}");
    for part in [
        "clip = \"project://assets/step.wav\"",
        "trigger = \"known\"",
        "trigger = \"riser\"",
        "next_bar",
        "next_cue",
        "name = \"drop\"",
        "dont_repeat_seconds = 0.5",
    ] {
        assert!(saved.contains(part), "{part} in {saved}");
    }

    // One edit saved is one step, each way, and the panel follows it.
    assert_eq!(label(&editor), format!("Save {EVENT_PATH}"));
    editor.click(UNDO);
    editor.settle("the save undoes", |editor| editor.disk(EVENT_PATH) == seed);
    editor.settle("the rows follow the undo", |editor| {
        editor.shown(ROWS).is_empty()
    });
    editor.click(REDO);
    editor.settle("the save redoes", |editor| editor.disk(EVENT_PATH) == saved);
    editor.settle("the rows follow the redo", |editor| {
        editor.shown(ROWS) == rows
    });

    // Reopened, the rows read as they were typed, and saving them again changes nothing.
    close(&mut editor);
    open(&mut editor, EVENT_PATH);
    editor.settle("the rows come back", |editor| editor.shown(ROWS) == rows);
    editor.type_into(ROWS, &rows);
    editor.click(SAVE);
    editor.settle_status("Saved");
    assert_eq!(editor.disk(EVENT_PATH), saved);
    editor.stop();
}

#[test]
fn a_trigger_nobody_declares_and_an_event_that_does_not_resolve_are_reported() {
    let _turn = managed_session_turn();
    let mut editor = project();
    open(&mut editor, EVENT_PATH);

    // A new name saves, because naming it here is how it comes to exist, and it says
    // so with what the project does know.
    editor.type_into(ROWS, &format!("knwon -> {HIT}"));
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    editor.settle_diagnostic("timeline.stingers.entries[0].trigger");
    editor.settle_diagnostic("No saved event declares trigger 'knwon'");
    editor.settle_diagnostic("The project's triggers are known");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.contains("knwon"), "{saved}");

    // From then on the project declares it, and it has nothing more to say.
    editor.type_into(ROWS, &format!("knwon -> {HIT}, dont_repeat=1"));
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    assert_eq!(editor.shown(DIAGNOSTICS), "");

    // A name another event holds is declared, and is no report at all.
    editor.type_into(ROWS, &format!("known -> {HIT}"));
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    assert_eq!(editor.shown(DIAGNOSTICS), "");
    let declared = editor.disk(EVENT_PATH);
    assert!(declared.contains("\"known\""), "{declared}");

    // An event that names nothing, or names what is not an event, does not save.
    let gone = "project://assets/audio/gone.acaciadata";
    editor.type_into(ROWS, &format!("known -> {gone}"));
    editor.click(SAVE);
    editor.settle_diagnostic("timeline.stingers.entries[0].event");
    editor.settle_diagnostic("names no asset in this project");
    assert_eq!(editor.shown(STATUS), "Unsaved changes");
    assert_eq!(editor.disk(EVENT_PATH), declared);

    editor.type_into(ROWS, "known -> project://assets/step.wav");
    editor.click(SAVE);
    editor.settle_diagnostic("does not read as an audio event");
    assert_eq!(editor.shown(STATUS), "Unsaved changes");
    assert_eq!(editor.disk(EVENT_PATH), declared);
    editor.stop();
}

#[test]
fn each_instrument_edits_the_table_it_holds_or_says_it_has_none() {
    let _turn = managed_session_turn();
    let mut editor = project();
    for (path, comment, kept) in [
        (SCORE_PATH, "# The score, by hand.\n", "loop_count = 0"),
        (MOODS_PATH, "# The moods, by hand.\n", "next_bar"),
    ] {
        open(&mut editor, path);
        assert!(
            editor.shown(NOTE).contains("instrument.stingers"),
            "{}",
            editor.shown(NOTE)
        );
        assert!(visible(&editor, FIELDS));
        editor.type_into(ROWS, &format!("known -> {HIT}, sync=next_beat"));
        editor.settle_status("Unsaved changes");
        editor.click(SAVE);
        editor.settle_status("Saved");
        let saved = editor.disk(path);
        assert!(saved.starts_with(comment), "{saved}");
        for part in [
            kept,
            FOOTSTEP,
            "stingers",
            "trigger = \"known\"",
            "next_beat",
        ] {
            assert!(saved.contains(part), "{part} in {saved}");
        }
        assert!(!saved.contains("timeline"), "{saved}");
        close(&mut editor);
        open(&mut editor, path);
        let rows = format!("known -> {HIT}, sync=next_beat");
        editor.settle("the rows come back", |editor| editor.shown(ROWS) == rows);
        close(&mut editor);
    }

    // The switch plays other events' tables and holds none of its own.
    let seed = editor.disk(GROUND_PATH);
    open(&mut editor, GROUND_PATH);
    assert_eq!(
        editor.shown(NOTE),
        "A switch instrument holds no stinger table."
    );
    assert!(!visible(&editor, FIELDS));
    assert_eq!(editor.disk(GROUND_PATH), seed);
    editor.stop();
}

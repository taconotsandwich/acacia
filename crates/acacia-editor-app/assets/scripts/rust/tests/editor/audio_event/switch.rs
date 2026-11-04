//! The switch panel's case table over a real document, and a label's rename.

use super::*;

const CASES: &str = "switch-cases";
const NOTE: &str = "switch-note";
const GRASS: &str = "project://assets/audio/combat.acaciadata";
const STONE: &str = "project://assets/audio/brick.acaciadata";
const SWITCHED: &str = r#"# Surfaces underfoot.
type = "acacia.audio.audioevent"
name = "steps"
bus = "Master"
priority = 128
max_instances = 32
stealing = "oldest"

[[parameters]]
name = "surface"

[parameters.kind]
type = "labeled"
labels = ["Wet, slick grass", "Stone"]
default = 0

[instrument]
type = "switch"
parameter = "surface"

[[instrument.cases]]
label = "Wet, slick grass"
event = "project://assets/audio/combat.acaciadata"

[[instrument.cases]]
label = "Stone"
event = "project://assets/audio/brick.acaciadata"
"#;

#[test]
fn a_renamed_label_follows_into_its_case_and_one_undo_takes_both_back() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.write_project_file(EVENT_PATH, SWITCHED);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(CASES);
    let table = format!("Wet, slick grass = {GRASS}\nStone = {STONE}");
    editor.settle("the table shows the cases", |editor| {
        editor.shown(CASES) == table
    });

    editor.type_into("switch-rename-from", "Stone");
    editor.type_into("switch-rename-to", "Granite");
    editor.click("switch-rename");
    let renamed = format!("Wet, slick grass = {GRASS}\nGranite = {STONE}");
    editor.settle("the table follows the rename", |editor| {
        editor.shown(CASES) == renamed
    });
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with("# Surfaces underfoot.\n"), "{saved}");
    for part in [
        "labels = [\"Wet, slick grass\", \"Granite\"]",
        "label = \"Wet, slick grass\"",
        "label = \"Granite\"",
    ] {
        assert!(saved.contains(part), "{part} in {saved}");
    }
    assert!(!saved.contains("Stone"), "{saved}");

    // The table is the document's: a row of its own saves and reads back.
    editor.type_into(CASES, &format!("Granite = {STONE}"));
    editor.settle("a label with no case shows", |editor| {
        editor.shown("switch-uncased").contains("Wet, slick grass")
    });
    editor.click(SAVE);
    editor.settle_status("Saved");
    let trimmed = editor.disk(EVENT_PATH);
    assert!(
        !trimmed.contains("label = \"Wet, slick grass\""),
        "{trimmed}"
    );
    assert!(
        trimmed.contains("labels = [\"Wet, slick grass\", \"Granite\"]"),
        "{trimmed}"
    );

    editor.click(UNDO);
    editor.settle("undo restores the table", |editor| {
        editor.disk(EVENT_PATH) == saved
    });
    editor.settle("the panel follows the undo", |editor| {
        editor.shown(CASES) == renamed
    });
    editor.stop();
}

#[test]
fn an_event_that_is_no_switch_stays_as_it_is_and_says_where_to_make_one() {
    let _turn = managed_session_turn();
    let mut editor = open_event(NOTE);
    editor.settle("the note names the instrument", |editor| {
        editor.shown(NOTE).contains("a single instrument")
    });
    assert_eq!(editor.shown("switch-cases"), "");
    editor.stop();
}

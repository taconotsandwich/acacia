//! Dialogue events: the tree and weights round trip, and the test plays what
//! the engine picks.

use super::*;
use crate::audio_documents::{AUDIO_WINDOW, EVENT_PATH};

const WINDOW: &str = "acacia-audio.delivery";
const NEW_NAME: &str = "delivery-new-name";
const NEW_REFERENCE: &str = "delivery-new-reference";
const NEW_DIALOGUE: &str = "delivery-new-dialogue";
const NEW_STATUS: &str = "delivery-status";
const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const SAVE: &str = "audio-doc-save";
const RELOAD: &str = "audio-doc-reload";
const UNDO: &str = "audio-doc-undo";
const REDO: &str = "audio-doc-redo";
const NEXT_PANEL: &str = "audio-doc-next-panel";
const ARGUMENTS: &str = "dialogue-arguments";
const ENTRIES: &str = "dialogue-entries";
const FALLBACK: &str = "dialogue-fallback";
const TREE: &str = "dialogue-tree";
const LABELS: &str = "dialogue-test-labels";
const SEED: &str = "dialogue-test-seed";
const TEST: &str = "dialogue-test";
const RESULT: &str = "dialogue-result";

const CLIP: &str = "project://assets/step.wav";
const EVENT: &str = "project://assets/audio/footstep.acaciadata";
const GONE: &str = "project://assets/audio/gone.acaciadata";
const SCENE: &str = "assets/audio/scene.acaciadata";

/// The panels cycle, and how many come before this one is not this test's.
fn show_dialogue(editor: &mut Documents) {
    editor.settle("a document panel shows", |editor| {
        canvas(editor, NEXT_PANEL).is_some()
    });
    for _ in 0..32 {
        if canvas(editor, ARGUMENTS).is_some() {
            return;
        }
        click(editor, NEXT_PANEL);
        let clicked = std::time::Instant::now();
        editor.settle("the next panel shows", |editor| {
            canvas(editor, ARGUMENTS).is_some()
                || clicked.elapsed() > std::time::Duration::from_secs(1)
        });
    }
    panic!("the dialogue panel never showed");
}

fn create(editor: &mut Documents, name: &str, reference: &str) {
    type_into(editor, NEW_NAME, name);
    type_into(editor, NEW_REFERENCE, reference);
    click(editor, NEW_DIALOGUE);
}

fn save(editor: &mut Documents) {
    settle_on(editor, STATUS, "Unsaved changes");
    click(editor, SAVE);
    settle_on(editor, STATUS, "Saved");
}

fn test_with(editor: &mut Documents, labels: &str, seed: &str) {
    type_into(editor, LABELS, labels);
    type_into(editor, SEED, seed);
    click(editor, TEST);
}

#[test]
fn dialogue_tree_and_weights_round_trip_and_the_test_plays_what_the_engine_picks() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(WINDOW, |_| {});

    // A new event has to play something the project holds.
    create(&mut editor, "scene", GONE);
    settle_in(&mut editor, NEW_STATUS, "names no asset");
    assert!(!editor.project.path().join(SCENE).exists());

    create(&mut editor, "scene", EVENT);
    show_dialogue(&mut editor);
    settle_on(&mut editor, ARGUMENTS, "speaker: anyone");
    settle_on(&mut editor, FALLBACK, EVENT);
    settle_on(&mut editor, TREE, &format!("Fallback: {EVENT}"));

    // The tree grows from the fields.
    let arguments = "speaker: hero, villain\nmood: calm, angry";
    let entries = format!("hero, calm = {CLIP} @ 3\nhero, calm = {EVENT}");
    type_into(&mut editor, ARGUMENTS, arguments);
    settle_on(&mut editor, ARGUMENTS, arguments);
    type_into(&mut editor, ENTRIES, &entries);
    settle_on(&mut editor, ENTRIES, &entries);
    settle_on(
        &mut editor,
        TREE,
        &format!(
            "speaker: hero\n  mood: calm\n    {CLIP} (weight 3)\n    {EVENT} (weight 1)\nFallback: {EVENT}"
        ),
    );

    // The test plays the draft: the weights show in the counts, the same seed
    // gives the same counts, and labels nothing matches take the fallback.
    test_with(&mut editor, "hero, calm", "7");
    settle_in(&mut editor, RESULT, " of 400");
    let drawn = editor.shown(RESULT);
    let heavy: usize = drawn
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{CLIP}: ")))
        .and_then(|counted| counted.strip_suffix(" of 400"))
        .unwrap_or_else(|| panic!("{drawn}"))
        .parse()
        .unwrap();
    assert!((260..=340).contains(&heavy), "{drawn}");
    test_with(&mut editor, "villain, calm", "7");
    settle_on(
        &mut editor,
        RESULT,
        &format!("{EVENT} (fallback): 400 of 400"),
    );
    test_with(&mut editor, "hero, calm", "7");
    settle_on(&mut editor, RESULT, &drawn);

    // Saved, it reads back the same.
    save(&mut editor);
    let saved = disk(&editor, SCENE);
    for part in ["\"dialogue\"", "\"villain\"", "\"angry\"", CLIP] {
        assert!(saved.contains(part), "{part} in {saved}");
    }
    click(&mut editor, RELOAD);
    settle_on(&mut editor, ARGUMENTS, arguments);
    settle_on(&mut editor, ENTRIES, &entries);
    settle_on(&mut editor, FALLBACK, EVENT);

    // With no fallback, the test says what the engine says.
    type_into(&mut editor, FALLBACK, "");
    settle_on(&mut editor, STATUS, "Unsaved changes");
    settle_in(&mut editor, TREE, "No fallback");
    test_with(&mut editor, "villain, calm", "7");
    settle_in(&mut editor, RESULT, "no entry matches");

    // Undo drops the unsaved edit. A saved one walks the editor's history.
    click(&mut editor, UNDO);
    settle_on(&mut editor, STATUS, "Saved");
    settle_on(&mut editor, FALLBACK, EVENT);
    type_into(&mut editor, FALLBACK, "");
    save(&mut editor);
    assert!(!disk(&editor, SCENE).contains("fallback"));
    click(&mut editor, UNDO);
    settle_on(&mut editor, FALLBACK, EVENT);
    assert_eq!(disk(&editor, SCENE), saved);
    click(&mut editor, REDO);
    settle_on(&mut editor, FALLBACK, "");
    assert!(!disk(&editor, SCENE).contains("fallback"));
    click(&mut editor, UNDO);
    settle_on(&mut editor, FALLBACK, EVENT);
    settle_on(&mut editor, STATUS, "Saved");

    // What could not import stops, at the field or at the save.
    for (text, why) in [
        (format!("hero = {CLIP}"), "one label or wildcard"),
        (format!("nobody, calm = {CLIP}"), "'nobody' is not a label"),
        (
            format!("hero, calm = {CLIP} @ many"),
            "'many' is not a weight",
        ),
    ] {
        type_into(&mut editor, ENTRIES, &text);
        settle_in(&mut editor, DIAGNOSTICS, why);
        assert_eq!(editor.shown(STATUS), "Saved");
    }
    type_into(&mut editor, ENTRIES, &format!("hero, calm = {GONE}"));
    settle_on(&mut editor, STATUS, "Unsaved changes");
    click(&mut editor, SAVE);
    settle_in(&mut editor, DIAGNOSTICS, "names no asset");
    assert_eq!(editor.shown(STATUS), "Unsaved changes");
    assert_eq!(disk(&editor, SCENE), saved);
    editor.stop();
}

#[test]
fn an_event_that_plays_no_dialogue_says_so_and_takes_no_lines() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    open_asset(&mut editor, EVENT_PATH);
    show_dialogue(&mut editor);
    settle_on(&mut editor, TREE, "This event does not play dialogue.");
    settle_on(&mut editor, ARGUMENTS, "");

    let before = disk(&editor, EVENT_PATH);
    type_into(&mut editor, ENTRIES, &format!("hero = {CLIP}"));
    settle_in(&mut editor, DIAGNOSTICS, "does not play dialogue");
    assert_eq!(editor.shown(STATUS), "Saved");
    click(&mut editor, TEST);
    settle_on(&mut editor, RESULT, "This event does not play dialogue.");
    assert_eq!(disk(&editor, EVENT_PATH), before);
    editor.stop();
}

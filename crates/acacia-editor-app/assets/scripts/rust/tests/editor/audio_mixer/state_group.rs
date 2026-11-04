//! The state group page: states, their snapshots and the transition table reach
//! the file and come back from it, one edit is one undo step, and a reference or
//! a name that would dangle is refused with the file untouched.

use super::{DIAGNOSTICS, REDO, UNDO, click, disk, type_into};
use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::{managed_session_turn, run_until_idle};

const STATES: &str = "mixer-state-group-states";
const TRANSITIONS: &str = "mixer-state-group-transitions";
const STATE: &str = "mixer-state-group-state";
const RENAME_TO: &str = "mixer-state-group-rename-to";
const SNAPSHOT: &str = "mixer-state-group-snapshot";
const FROM: &str = "mixer-state-group-from";
const TO: &str = "mixer-state-group-to";
const SECONDS: &str = "mixer-state-group-seconds";
const SHAPE: &str = "mixer-state-group-shape";
const ADD: &str = "mixer-state-group-add";
const REMOVE: &str = "mixer-state-group-remove";
const RENAME: &str = "mixer-state-group-rename";
const MAKE_DEFAULT: &str = "mixer-state-group-make-default";
const MAP: &str = "mixer-state-group-map";
const CLEAR_MAP: &str = "mixer-state-group-clear-map";
const SET_TRANSITION: &str = "mixer-state-group-set-transition";
const REMOVE_TRANSITION: &str = "mixer-state-group-remove-transition";
const SET_DEFAULT_FADE: &str = "mixer-state-group-set-default-fade";

const GROUP_PATH: &str = "assets/audio/combat.acaciadata";
const SNAPSHOT_PATH: &str = "assets/audio/underwater.acaciadata";
const GROUP: &str = "type = \"acacia.audio.audiostategroup\"\nname = \"combat\"\nfuture_key = \"kept\"\ndefault_state = \"calm\"\n\n[[states]]\nname = \"calm\"\n\n[[states]]\nname = \"alert\"\n";
const DANGLING: &str = "type = \"acacia.audio.audiostategroup\"\nname = \"combat\"\ndefault_state = \"calm\"\n\n[[states]]\nname = \"calm\"\nsnapshot = \"project://assets/audio/gone.acaciadata\"\n";

fn group_page(text: &'static str) -> Documents {
    let write = move |session: &mut acacia_editor::session::EditorSession| {
        let path = std::path::Path::new(session.project_path()).join(GROUP_PATH);
        std::fs::write(path, text).unwrap();
    };
    let mut editor = Documents::package_window(AUDIO_WINDOW, write);
    let opened = editor
        .thread
        .handle()
        .with_services(|services| {
            let asset = services
                .session()
                .borrow()
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == GROUP_PATH)
                .cloned()
                .ok_or_else(|| format!("no asset at {GROUP_PATH}"))?;
            services.open_asset_in_extension_window(&asset)
        })
        .unwrap();
    assert_eq!(opened, Ok(true));
    run_until_idle(&mut editor.app);
    editor.settle("the group's states show", |editor| {
        !editor.shown(STATES).is_empty()
    });
    editor
}

fn add_state(editor: &mut Documents, name: &str) {
    type_into(editor, STATE, name);
    click(editor, ADD);
    let shown = format!("{name}: ");
    editor.settle(&format!("{name} shows"), |editor| {
        editor.shown(STATES).contains(&shown)
    });
}

fn set_transition(editor: &mut Documents, from: &str, to: &str, seconds: &str, shape: &str) {
    type_into(editor, FROM, from);
    type_into(editor, TO, to);
    type_into(editor, SECONDS, seconds);
    type_into(editor, SHAPE, shape);
    click(editor, SET_TRANSITION);
    let shown = format!("{from} to {to}: {seconds} s {shape}");
    editor.settle(&format!("{from} to {to} shows"), |editor| {
        editor.shown(TRANSITIONS).contains(&shown)
    });
}

#[test]
fn a_group_writes_undoes_and_reads_back_from_the_file() {
    let _turn = managed_session_turn();
    let mut editor = group_page(GROUP);

    add_state(&mut editor, "panic");
    type_into(&mut editor, SNAPSHOT, SNAPSHOT_PATH);
    click(&mut editor, MAP);
    editor.settle("the map shows", |editor| {
        editor
            .shown(STATES)
            .contains("panic: holds project://assets/audio/underwater.acaciadata")
    });
    set_transition(&mut editor, "calm", "panic", "0.5", "ease_in");
    type_into(&mut editor, SECONDS, "0.25");
    type_into(&mut editor, SHAPE, "");
    click(&mut editor, SET_DEFAULT_FADE);
    editor.settle("the default fade shows", |editor| {
        editor.shown(TRANSITIONS).contains("Default: 0.25 s linear")
    });
    type_into(&mut editor, STATE, "alert");
    click(&mut editor, MAKE_DEFAULT);
    editor.settle("the default moves", |editor| {
        editor.shown(STATES).contains("alert (default)")
    });
    let written = disk(&editor, GROUP_PATH);
    assert!(written.contains("future_key = \"kept\""), "{written}");
    assert!(written.contains("default_state = \"alert\""), "{written}");

    // One edit, one step: undo gives the default back and leaves the rest.
    click(&mut editor, UNDO);
    editor.settle("the default is undone", |editor| {
        editor.shown(STATES).contains("calm (default)")
    });
    assert!(disk(&editor, GROUP_PATH).contains("default_state = \"calm\""));
    assert!(
        editor
            .shown(TRANSITIONS)
            .contains("calm to panic: 0.5 s ease_in")
    );
    click(&mut editor, REDO);
    editor.settle("the default is back", |editor| {
        editor.shown(STATES).contains("alert (default)")
    });
    assert_eq!(disk(&editor, GROUP_PATH), written);

    // A rename follows the table and the default, and undoes as one step.
    type_into(&mut editor, STATE, "alert");
    type_into(&mut editor, RENAME_TO, "tense");
    click(&mut editor, RENAME);
    editor.settle("the rename shows", |editor| {
        editor.shown(STATES).contains("tense (default)")
    });
    click(&mut editor, UNDO);
    editor.settle("the rename is undone", |editor| {
        editor.shown(STATES).contains("alert (default)")
    });
    assert_eq!(disk(&editor, GROUP_PATH), written);

    // Clearing a map and removing a transition take only themselves.
    type_into(&mut editor, STATE, "panic");
    click(&mut editor, CLEAR_MAP);
    editor.settle("the map clears", |editor| {
        editor
            .shown(STATES)
            .contains("panic: leaves the mix as authored")
    });
    type_into(&mut editor, FROM, "calm");
    type_into(&mut editor, TO, "panic");
    click(&mut editor, REMOVE_TRANSITION);
    editor.settle("the fade goes back to the default", |editor| {
        editor.shown(TRANSITIONS).contains("calm to panic: default")
    });
    click(&mut editor, UNDO);
    click(&mut editor, UNDO);
    editor.settle("both are undone", |editor| {
        editor.shown(STATES).contains("panic: holds")
            && editor.shown(TRANSITIONS).contains("calm to panic: 0.5 s")
    });
    assert_eq!(disk(&editor, GROUP_PATH), written);
    editor.stop();

    let saved: &'static str = Box::leak(written.into_boxed_str());
    let mut reopened = group_page(saved);
    reopened.settle("the group reads back", |editor| {
        let (states, table) = (editor.shown(STATES), editor.shown(TRANSITIONS));
        states.contains("alert (default)")
            && states.contains("panic: holds project://assets/audio/underwater.acaciadata")
            && table.contains("Default: 0.25 s linear")
            && table.contains("calm to panic: 0.5 s ease_in")
    });
    reopened.stop();
}

#[test]
fn a_reference_or_a_name_that_would_dangle_is_refused() {
    let _turn = managed_session_turn();
    let mut editor = group_page(GROUP);
    set_transition(&mut editor, "calm", "alert", "1", "linear");
    let before = disk(&editor, GROUP_PATH);

    let refused = |editor: &mut Documents, says: &str| {
        editor.settle(&format!("the page says {says}"), |editor| {
            editor.shown(DIAGNOSTICS).contains(says)
        });
    };
    type_into(&mut editor, STATE, "alert");
    type_into(&mut editor, SNAPSHOT, "assets/audio/gone.acaciadata");
    click(&mut editor, MAP);
    refused(&mut editor, "No asset is at assets/audio/gone.acaciadata");
    type_into(&mut editor, SNAPSHOT, EVENT_PATH);
    click(&mut editor, MAP);
    refused(&mut editor, "is not a snapshot");
    click(&mut editor, REMOVE);
    refused(&mut editor, "calm to alert");
    type_into(&mut editor, STATE, "calm");
    click(&mut editor, REMOVE);
    refused(&mut editor, "is the default state");
    type_into(&mut editor, FROM, "calm");
    type_into(&mut editor, TO, "panic");
    click(&mut editor, SET_TRANSITION);
    refused(&mut editor, "unknown state 'panic'");
    type_into(&mut editor, STATE, "panic");
    click(&mut editor, MAKE_DEFAULT);
    refused(&mut editor, "default_state");
    assert_eq!(disk(&editor, GROUP_PATH), before);
    editor.stop();
}

#[test]
fn a_dangling_reference_on_disk_is_flagged_and_can_be_mapped_away() {
    let _turn = managed_session_turn();
    let mut editor = group_page(DANGLING);
    editor.settle("the dangling reference shows", |editor| {
        editor
            .shown(STATES)
            .contains("gone.acaciadata: No asset is at assets/audio/gone.acaciadata")
    });

    type_into(&mut editor, STATE, "calm");
    type_into(&mut editor, SNAPSHOT, SNAPSHOT_PATH);
    click(&mut editor, MAP);
    editor.settle("the map replaces it", |editor| {
        editor
            .shown(STATES)
            .contains("calm (default): holds project://assets/audio/underwater.acaciadata")
    });
    let written = disk(&editor, GROUP_PATH);
    assert!(!written.contains("gone"), "{written}");
    editor.stop();
}

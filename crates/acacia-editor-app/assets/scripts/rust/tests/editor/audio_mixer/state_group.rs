//! The state group page: states, their snapshots and the transition table reach
//! the file and come back from it, one edit is one undo step, and a reference or
//! a name that would dangle is refused with the file untouched.

use super::{DIAGNOSTICS, REDO, UNDO};
use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::{managed_session_turn, run_until_idle};

pub(super) const STATES: &str = "mixer-state-group-states";
pub(super) const TRANSITIONS: &str = "mixer-state-group-transitions";
pub(super) const STATE: &str = "mixer-state-group-state";
pub(super) const RENAME_TO: &str = "mixer-state-group-rename-to";
pub(super) const SNAPSHOT: &str = "mixer-state-group-snapshot";
const FROM: &str = "mixer-state-group-from";
const TO: &str = "mixer-state-group-to";
pub(super) const SECONDS: &str = "mixer-state-group-seconds";
pub(super) const SHAPE: &str = "mixer-state-group-shape";
const ADD: &str = "mixer-state-group-add";
const REMOVE: &str = "mixer-state-group-remove";
pub(super) const RENAME: &str = "mixer-state-group-rename";
pub(super) const MAKE_DEFAULT: &str = "mixer-state-group-make-default";
pub(super) const MAP: &str = "mixer-state-group-map";
const CLEAR_MAP: &str = "mixer-state-group-clear-map";
const SET_TRANSITION: &str = "mixer-state-group-set-transition";
const REMOVE_TRANSITION: &str = "mixer-state-group-remove-transition";
pub(super) const SET_DEFAULT_FADE: &str = "mixer-state-group-set-default-fade";

pub(super) const GROUP_PATH: &str = "assets/audio/combat.acaciadata";
pub(super) const SNAPSHOT_PATH: &str = "assets/audio/underwater.acaciadata";
pub(super) const GROUP: &str = "type = \"acacia.audio.audiostategroup\"\nname = \"combat\"\nfuture_key = \"kept\"\ndefault_state = \"calm\"\n\n[[states]]\nname = \"calm\"\n\n[[states]]\nname = \"alert\"\n";
const DANGLING: &str = "type = \"acacia.audio.audiostategroup\"\nname = \"combat\"\ndefault_state = \"calm\"\n\n[[states]]\nname = \"calm\"\nsnapshot = \"project://assets/audio/gone.acaciadata\"\n";

pub(super) fn group_page(text: &'static str) -> Documents {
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

pub(super) fn add_state(editor: &mut Documents, name: &str) {
    editor.type_into(STATE, name);
    editor.click(ADD);
    let shown = format!("{name}: ");
    editor.settle(&format!("{name} shows"), |editor| {
        editor.shown(STATES).contains(&shown)
    });
}

pub(super) fn set_transition(
    editor: &mut Documents,
    from: &str,
    to: &str,
    seconds: &str,
    shape: &str,
) {
    editor.type_into(FROM, from);
    editor.type_into(TO, to);
    editor.type_into(SECONDS, seconds);
    editor.type_into(SHAPE, shape);
    editor.click(SET_TRANSITION);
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
    editor.type_into(SNAPSHOT, SNAPSHOT_PATH);
    editor.click(MAP);
    editor.settle("the map shows", |editor| {
        editor
            .shown(STATES)
            .contains("panic: holds project://assets/audio/underwater.acaciadata")
    });
    set_transition(&mut editor, "calm", "panic", "0.5", "ease_in");
    editor.type_into(SECONDS, "0.25");
    editor.type_into(SHAPE, "");
    editor.click(SET_DEFAULT_FADE);
    editor.settle("the default fade shows", |editor| {
        editor.shown(TRANSITIONS).contains("Default: 0.25 s linear")
    });
    editor.type_into(STATE, "alert");
    editor.click(MAKE_DEFAULT);
    editor.settle("the default moves", |editor| {
        editor.shown(STATES).contains("alert (default)")
    });
    let written = editor.disk(GROUP_PATH);
    assert!(written.contains("future_key = \"kept\""), "{written}");
    assert!(written.contains("default_state = \"alert\""), "{written}");

    // One edit, one step: undo gives the default back and leaves the rest.
    editor.click(UNDO);
    editor.settle("the default is undone", |editor| {
        editor.shown(STATES).contains("calm (default)")
    });
    assert!(editor.disk(GROUP_PATH).contains("default_state = \"calm\""));
    assert!(
        editor
            .shown(TRANSITIONS)
            .contains("calm to panic: 0.5 s ease_in")
    );
    editor.click(REDO);
    editor.settle("the default is back", |editor| {
        editor.shown(STATES).contains("alert (default)")
    });
    assert_eq!(editor.disk(GROUP_PATH), written);

    // A rename follows the table and the default, and undoes as one step.
    editor.type_into(STATE, "alert");
    editor.type_into(RENAME_TO, "tense");
    editor.click(RENAME);
    editor.settle("the rename shows", |editor| {
        editor.shown(STATES).contains("tense (default)")
    });
    editor.click(UNDO);
    editor.settle("the rename is undone", |editor| {
        editor.shown(STATES).contains("alert (default)")
    });
    assert_eq!(editor.disk(GROUP_PATH), written);

    // Clearing a map and removing a transition take only themselves.
    editor.type_into(STATE, "panic");
    editor.click(CLEAR_MAP);
    editor.settle("the map clears", |editor| {
        editor
            .shown(STATES)
            .contains("panic: leaves the mix as authored")
    });
    editor.type_into(FROM, "calm");
    editor.type_into(TO, "panic");
    editor.click(REMOVE_TRANSITION);
    editor.settle("the fade goes back to the default", |editor| {
        editor.shown(TRANSITIONS).contains("calm to panic: default")
    });
    editor.click(UNDO);
    editor.click(UNDO);
    editor.settle("both are undone", |editor| {
        editor.shown(STATES).contains("panic: holds")
            && editor.shown(TRANSITIONS).contains("calm to panic: 0.5 s")
    });
    assert_eq!(editor.disk(GROUP_PATH), written);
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
    let before = editor.disk(GROUP_PATH);

    let refused = |editor: &mut Documents, says: &str| {
        editor.settle(&format!("the page says {says}"), |editor| {
            editor.shown(DIAGNOSTICS).contains(says)
        });
    };
    editor.type_into(STATE, "alert");
    editor.type_into(SNAPSHOT, "assets/audio/gone.acaciadata");
    editor.click(MAP);
    refused(&mut editor, "No asset is at assets/audio/gone.acaciadata");
    editor.type_into(SNAPSHOT, EVENT_PATH);
    editor.click(MAP);
    refused(&mut editor, "is not a snapshot");
    editor.click(REMOVE);
    refused(&mut editor, "calm to alert");
    editor.type_into(STATE, "calm");
    editor.click(REMOVE);
    refused(&mut editor, "is the default state");
    editor.type_into(FROM, "calm");
    editor.type_into(TO, "panic");
    editor.click(SET_TRANSITION);
    refused(&mut editor, "unknown state 'panic'");
    editor.type_into(STATE, "panic");
    editor.click(MAKE_DEFAULT);
    refused(&mut editor, "default_state");
    assert_eq!(editor.disk(GROUP_PATH), before);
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

    editor.type_into(STATE, "calm");
    editor.type_into(SNAPSHOT, SNAPSHOT_PATH);
    editor.click(MAP);
    editor.settle("the map replaces it", |editor| {
        editor
            .shown(STATES)
            .contains("calm (default): holds project://assets/audio/underwater.acaciadata")
    });
    let written = editor.disk(GROUP_PATH);
    assert!(!written.contains("gone"), "{written}");
    editor.stop();
}

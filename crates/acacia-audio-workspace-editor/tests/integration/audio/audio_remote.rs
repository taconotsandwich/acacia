//! Remote live connections in the running editor: the real window, on the real
//! service over loopback. Every token here is a generated test value.

#[path = "audio_remote/game.rs"]
mod game;

use std::cell::RefCell;

use acacia_audio::config::db_to_linear;

use crate::audio_documents::{Documents, EVENT_PATH};
use crate::*;

use game::Game;

const WINDOW: &str = "acacia-audio.remote";
const TOKEN: &str = "12345678901234567890123456789012";
const OTHER_TOKEN: &str = "abcdefghijklmnopqrstuvwxyz012345";
const MIXER_PATH: &str = "settings/project/audio_mixer.acaciadata";
const AUTHORED: &str = r#"# The project's mix, as its author left it.
type = "AudioMixerSettings"

[master]
volume_db = 0.0

[[buses]]
name = "Music"
id = 1
# Under the dialogue.
volume_db = -3.0

[[buses.effects]]
type = "Gain"
gain_db = -2.5

[[buses]]
name = "Stems"
id = 2
parent = "Music"

[[vcas]]
name = "Group"
volume_db = -1.5
"#;

const EVENT: &str = r#"# Footsteps on every surface.
type = "acacia.audio.audioevent"
name = "footstep"
bus = "Master"
priority = 128
max_instances = 4
stealing = "none"

[instrument]
type = "single"
clip = "project://assets/step.wav"

[[parameters]]
name = "surface"
kind = { type = "continuous", min = 0.0, max = 1.0, default = 0.25 }
"#;

/// What a binding of the window holds.
fn bound(editor: &Documents, binding: &str) -> String {
    let Some(canvas) = editor.canvas("remote-status") else {
        return String::new();
    };
    let store = editor.app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    match acacia_ui_mount::presentation_binding(
        document,
        acacia_ui_api::UiBindingId::from_name(binding),
    ) {
        Ok(Some(acacia_ui_mount::UiBindingValue::Text(text))) => text.to_string(),
        _ => String::new(),
    }
}

/// Run the game and the editor until `binding` holds `text`.
fn settle_on(editor: &mut Documents, game: &RefCell<Game>, binding: &str, text: &str) {
    let what = format!("{binding} holds '{text}'");
    editor.settle(&what, |editor| {
        game.borrow_mut().frame();
        bound(editor, binding).contains(text)
    });
}

fn connect(editor: &mut Documents, game: &RefCell<Game>, token: &str) {
    let address = game.borrow().address().to_string();
    editor.type_into("remote-address", &address);
    editor.type_into("remote-token", token);
    editor.click("remote-connect");
}

fn live(editor: &mut Documents, game: &RefCell<Game>) {
    settle_on(editor, game, "remote_status", "Live.");
}

/// Play `value` on a control the window lists.
fn play(editor: &mut Documents, game: &RefCell<Game>, key: &str, value: &str) {
    settle_on(editor, game, "remote_controls", key);
    editor.type_into("remote-control", key);
    editor.type_into("remote-value", value);
    editor.click("remote-play");
}

fn save(editor: &mut Documents, rows: &str) {
    editor.type_into("remote-rows", rows);
    editor.click("remote-save");
}

fn window_on(authored: &str) -> Documents {
    let editor = Documents::package_window(WINDOW, |_| {});
    editor.write_outside(MIXER_PATH, authored);
    editor
}

#[test]
fn nothing_reaches_the_file_until_saved_and_one_undo_takes_a_save_back() {
    let _turn = managed_session_turn();
    let mut editor = window_on(AUTHORED);
    let game = RefCell::new(Game::start(AUTHORED, TOKEN));
    connect(&mut editor, &game, TOKEN);
    live(&mut editor, &game);

    play(&mut editor, &game, "bus Music", "-6.5");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -6.5, not saved",
    );
    play(&mut editor, &game, "vca Group", "-2");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "VCA Group volume: -2, not saved",
    );
    play(&mut editor, &game, "effect Music 0 gain_db", "-4");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "gain_db: -4, not saved",
    );
    assert!((game.borrow().volume("Music") - db_to_linear(-6.5)).abs() < 1e-3);
    assert_eq!(editor.disk(MIXER_PATH), AUTHORED, "playing writes nothing");

    save(&mut editor, "1");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -6.5, saved",
    );
    let first_save = editor.disk(MIXER_PATH);
    assert!(first_save.contains("volume_db = -6.5"), "{first_save}");
    assert!(first_save.contains("# Under the dialogue."), "{first_save}");
    assert!(first_save.contains("# The project's mix"), "{first_save}");
    assert!(
        first_save.contains("gain_db = -2.5"),
        "only the row named: {first_save}"
    );

    save(&mut editor, "");
    settle_on(
        &mut editor,
        &game,
        "remote_result",
        "Saved 2 changes as one undo step.",
    );
    let second_save = editor.disk(MIXER_PATH);
    assert!(second_save.contains("gain_db = -4"), "{second_save}");
    assert!(second_save.contains("volume_db = -2"), "{second_save}");

    editor.click("remote-undo");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "gain_db: -4, not saved",
    );
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "VCA Group volume: -2, not saved",
    );
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -6.5, saved",
    );
    assert_eq!(
        editor.disk(MIXER_PATH),
        first_save,
        "one undo, the whole save"
    );

    editor.click("remote-redo");
    settle_on(&mut editor, &game, "remote_changes", "gain_db: -4, saved");
    assert_eq!(editor.disk(MIXER_PATH), second_save);

    editor.click("remote-undo");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "gain_db: -4, not saved",
    );
    editor.click("remote-undo");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -6.5, not saved",
    );
    assert_eq!(
        editor.disk(MIXER_PATH),
        AUTHORED,
        "back to the author's bytes"
    );
    editor.stop();
}

#[test]
fn a_place_changed_outside_refuses_the_save_and_another_place_does_not() {
    let _turn = managed_session_turn();
    let mut editor = window_on(AUTHORED);
    let game = RefCell::new(Game::start(AUTHORED, TOKEN));
    connect(&mut editor, &game, TOKEN);
    live(&mut editor, &game);
    play(&mut editor, &game, "bus Music", "-6.5");
    play(&mut editor, &game, "vca Group", "-2");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "VCA Group volume: -2, not saved",
    );

    let theirs = AUTHORED.replace("volume_db = -3.0", "volume_db = -9.0");
    editor.write_outside(MIXER_PATH, &theirs);
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "conflict: the file now holds -9",
    );

    save(&mut editor, "");
    settle_on(&mut editor, &game, "remote_result", "Nothing was saved");
    assert_eq!(
        editor.disk(MIXER_PATH),
        theirs,
        "every row asked for, or none"
    );

    // The row that stands on another place can still go, past the edit outside.
    let also = theirs.replace("parent = \"Music\"", "parent = \"Music\"\nvolume_db = -7.0");
    editor.write_outside(MIXER_PATH, &also);
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "VCA Group volume: -2, not saved",
    );
    save(&mut editor, "2");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "VCA Group volume: -2, saved",
    );
    let saved = editor.disk(MIXER_PATH);
    assert!(saved.contains("volume_db = -9.0"), "{saved}");
    assert!(saved.contains("volume_db = -7.0"), "{saved}");
    assert!(saved.contains("# Under the dialogue."), "{saved}");

    // Played again, the row stands on what the file holds now.
    play(&mut editor, &game, "bus Music", "-5");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -5, not saved",
    );
    save(&mut editor, "");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -5, saved",
    );
    let saved = editor.disk(MIXER_PATH);
    assert!(saved.contains("volume_db = -5"), "{saved}");
    assert!(saved.contains("volume_db = -7.0"), "{saved}");

    save(&mut editor, "");
    settle_on(&mut editor, &game, "remote_result", "Nothing to save.");
    editor.type_into("remote-rows", "");
    editor.click("remote-discard");
    settle_on(&mut editor, &game, "remote_result", "Discarded 2 changes.");
    assert_eq!(editor.disk(MIXER_PATH), saved, "discarding touches no file");
    editor.stop();
}

#[test]
fn a_refused_token_connects_to_nothing_and_a_restart_replays_nothing() {
    let _turn = managed_session_turn();
    let mut editor = window_on(AUTHORED);
    let game = RefCell::new(Game::start(AUTHORED, TOKEN));

    connect(&mut editor, &game, OTHER_TOKEN);
    settle_on(&mut editor, &game, "remote_status", "authentication failed");
    editor.type_into("remote-control", "bus Music");
    editor.type_into("remote-value", "-6.5");
    editor.click("remote-play");
    settle_on(&mut editor, &game, "remote_result", "not been inspected");
    assert!(bound(&editor, "remote_changes").is_empty());
    assert!(!bound(&editor, "remote_status").contains(OTHER_TOKEN));

    connect(&mut editor, &game, TOKEN);
    live(&mut editor, &game);
    play(&mut editor, &game, "bus Music", "-6.5");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -6.5, not saved",
    );

    game.borrow_mut().restart();
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "played on an earlier run",
    );
    live(&mut editor, &game);
    let authored = game.borrow().volume("Music");
    assert!(
        (authored - db_to_linear(-3.0)).abs() < 1e-3,
        "nothing replayed"
    );
    assert_eq!(editor.disk(MIXER_PATH), AUTHORED);

    play(&mut editor, &game, "bus Music", "-7");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -7, not saved",
    );
    assert!(!bound(&editor, "remote_changes").contains("earlier run"));
    save(&mut editor, "");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -7, saved",
    );
    assert!(editor.disk(MIXER_PATH).contains("volume_db = -7"));

    editor.click("remote-disconnect");
    settle_on(&mut editor, &game, "remote_status", "Not connected.");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -7, saved",
    );
    editor.stop();
}

#[test]
fn an_edit_on_a_run_that_has_gone_is_refused_and_keeps_nothing() {
    let _turn = managed_session_turn();
    let mut editor = window_on(AUTHORED);
    let game = RefCell::new(Game::start(AUTHORED, TOKEN));
    connect(&mut editor, &game, TOKEN);
    live(&mut editor, &game);
    settle_on(&mut editor, &game, "remote_controls", "bus Music");

    // No frame of the game runs between the reload and the click, so the edit
    // carries the run the window last saw.
    game.borrow_mut().reload_audio();
    let before = game.borrow().volume("Music");
    editor.type_into("remote-control", "bus Music");
    editor.type_into("remote-value", "-6.5");
    editor.click("remote-play");
    settle_on(&mut editor, &game, "remote_notes", "restarted before");
    assert!(bound(&editor, "remote_changes").is_empty());
    assert_eq!(game.borrow().volume("Music"), before);
    assert_eq!(editor.disk(MIXER_PATH), AUTHORED);

    // A voice only the new run has shows its report has come.
    let voice = game.borrow_mut().voice();
    settle_on(
        &mut editor,
        &game,
        "remote_controls",
        &format!("voice {}", voice.0),
    );
    play(&mut editor, &game, "bus Music", "-6.5");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "bus Music volume: -6.5, not saved",
    );
    editor.stop();
}

#[test]
fn an_event_saves_to_its_asset_and_a_voice_saves_to_nothing() {
    let _turn = managed_session_turn();
    let mut editor = window_on(AUTHORED);
    editor.write_outside(EVENT_PATH, EVENT);
    let game = RefCell::new(Game::start(AUTHORED, TOKEN));
    let event = game.borrow_mut().event(EVENT);
    let voice = game.borrow_mut().voice();
    connect(&mut editor, &game, TOKEN);
    live(&mut editor, &game);

    let key = format!("event footstep {} surface", event.0);
    play(&mut editor, &game, &key, "0.75");
    settle_on(
        &mut editor,
        &game,
        "remote_changes",
        "event footstep parameter surface default: 0.75, not saved",
    );
    assert_eq!(editor.disk(EVENT_PATH), EVENT);

    play(&mut editor, &game, &format!("voice {}", voice.0), "0.5");
    settle_on(&mut editor, &game, "remote_notes", "A voice lasts");
    assert!(!bound(&editor, "remote_changes").contains("voice"));

    save(&mut editor, "");
    settle_on(&mut editor, &game, "remote_changes", "0.75, saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.contains("default = 0.75"), "{saved}");
    assert!(saved.contains("# Footsteps on every surface."), "{saved}");

    editor.click("remote-undo");
    settle_on(&mut editor, &game, "remote_changes", "0.75, not saved");
    assert_eq!(editor.disk(EVENT_PATH), EVENT);
    editor.stop();
}

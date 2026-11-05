//! A switch authored in the window and played from the file it saved: the cases
//! heard, the crossfade between them, and a parameter of owner scope giving two
//! owners of the one event two different cases.

use acacia_audio_editor::audio::Quantization;

use super::stage::{Stage, assert_level, show_panel};
use super::*;

const GRASS: &str = "project://assets/audio/combat.acaciadata";
const STONE: &str = "project://assets/audio/brick.acaciadata";
const RAIN: &str = "project://assets/audio/speech.acaciadata";
const GRASS_LEVEL: f32 = 0.25;
const STONE_LEVEL: f32 = 0.5;
const RAIN_LEVEL: f32 = 0.125;

/// The footstep event as the window turns it into a switch on `surface`, of this
/// scope, whose `water` label no case answers.
fn author_switch(scope: &str, crossfade: &str) -> String {
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.open_asset(EVENT_PATH);
    show_panel(&mut editor, "Parameters");
    for (field, value) in [
        ("name", "surface"),
        ("kind", "labeled"),
        ("labels", "grass\nstone\nwater"),
        ("default", "grass"),
        ("scope", scope),
    ] {
        editor.type_into(&format!("sync-parameter-{field}"), value);
    }
    editor.click("sync-parameter-set");
    editor.settle("the parameter shows", |editor| {
        editor.shown("sync-parameter-list").contains("surface")
    });
    show_panel(&mut editor, "Instrument");
    editor.click("instrument-kind-switch");
    editor.settle("the kind changes", |editor| {
        editor.shown("instrument-kind") == "switch"
    });
    show_panel(&mut editor, "Switch");
    editor.type_into("switch-cases", &format!("grass = {GRASS}\nstone = {STONE}"));
    editor.type_into("switch-default", RAIN);
    editor.type_into("switch-crossfade", crossfade);
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    editor.stop();
    saved
}

/// `saved`, with its cases naming sounds that hold their own levels.
fn cast(stage: &Stage, saved: &str) -> String {
    saved
        .replace(GRASS, &stage.tone_event("grass", GRASS_LEVEL))
        .replace(STONE, &stage.tone_event("stone", STONE_LEVEL))
        .replace(RAIN, &stage.tone_event("rain", RAIN_LEVEL))
}

#[test]
fn the_saved_switch_is_heard_moving_between_its_cases_over_its_crossfade() {
    const CROSSFADE: usize = 4_800;
    let _turn = managed_session_turn();
    let saved = author_switch("instance", "0.1 linear");
    let mut stage = Stage::new();
    let playable = cast(&stage, &saved);
    let id = stage.start(&playable, 1);
    assert_level(stage.rest(1_024), GRASS_LEVEL, "the default label's case");
    assert_eq!(stage.events().parameter_label(id, "surface"), Some("grass"));

    stage
        .events()
        .set_parameter_label(id, "surface", "stone")
        .unwrap();
    let heard = stage.play(CROSSFADE + 1_024);
    assert_level(*heard.last().unwrap(), STONE_LEVEL, "the case moved to");
    assert_eq!(stage.voices().len(), 1, "the old case is gone");

    // Linear gains that sum to one walk straight from one level to the other.
    let between = |sample: &f32| *sample > GRASS_LEVEL + 0.001 && *sample < STONE_LEVEL - 0.001;
    let begins = heard
        .iter()
        .position(between)
        .expect("a crossfade is heard");
    let lasts = heard.iter().filter(|sample| between(sample)).count();
    assert!(
        lasts.abs_diff(CROSSFADE) < 256,
        "the crossfade took {lasts} frames"
    );
    assert_level(
        heard[begins + CROSSFADE / 2],
        (GRASS_LEVEL + STONE_LEVEL) / 2.0,
        "half way across",
    );
    assert!(
        heard.windows(2).all(|pair| pair[1] >= pair[0] - 0.001),
        "a crossfade only rises between these levels"
    );

    // The label no case answers plays the default event.
    stage
        .events()
        .set_parameter_label(id, "surface", "water")
        .unwrap();
    assert_level(stage.rest(CROSSFADE + 1_024), RAIN_LEVEL, "the default");
}

#[test]
fn two_owners_of_the_saved_switch_hear_their_own_cases() {
    const SETTLED: usize = 2_048;
    let _turn = managed_session_turn();
    let saved = author_switch("owner", "0.02 linear");
    assert!(saved.contains("flags = \"OWNER\""), "{saved}");
    let mut stage = Stage::new();
    let playable = cast(&stage, &saved);

    // An owner value needs a declaration to write to, which an instance brings.
    let on_rock = stage.create(&playable);
    let on_pond = stage.create(&playable);
    let rock = stage.events().register_audio_owner().unwrap();
    let pond = stage.events().register_audio_owner().unwrap();
    stage
        .events()
        .set_owner_parameter(rock, "surface", 1.0)
        .unwrap();
    stage
        .events()
        .set_owner_parameter(pond, "surface", 2.0)
        .unwrap();

    // One at a time, so a level names whose case it is.
    stage.events().set_audio_owner(on_rock, rock).unwrap();
    stage
        .events()
        .start(on_rock, Quantization::Immediate)
        .unwrap();
    stage.settle_voices(1);
    assert_level(stage.rest(SETTLED), STONE_LEVEL, "the first owner's case");
    assert_eq!(
        stage.events().parameter_label(on_rock, "surface"),
        Some("stone")
    );

    stage.events().set_audio_owner(on_pond, pond).unwrap();
    stage
        .events()
        .start(on_pond, Quantization::Immediate)
        .unwrap();
    stage.settle_voices(2);
    assert_eq!(
        stage.events().parameter_label(on_pond, "surface"),
        Some("water")
    );
    assert_level(
        stage.rest(SETTLED),
        STONE_LEVEL + RAIN_LEVEL,
        "both owners' cases",
    );

    // One owner moving leaves the other's case alone, whichever way it moves.
    stage
        .events()
        .set_parameter_label(on_pond, "surface", "grass")
        .unwrap();
    assert_level(
        stage.rest(SETTLED),
        STONE_LEVEL + GRASS_LEVEL,
        "the second owner moved",
    );
    assert_eq!(
        stage.events().parameter_label(on_rock, "surface"),
        Some("stone")
    );

    // The shared value reaches neither while each holds its own.
    stage.events().set_global_parameter("surface", 2.0).unwrap();
    assert_level(
        stage.rest(SETTLED),
        STONE_LEVEL + GRASS_LEVEL,
        "the fallback changed under both",
    );

    // An owner that goes away leaves its instance on the shared value.
    stage.events().release_audio_owner(pond).unwrap();
    assert_level(
        stage.rest(SETTLED),
        STONE_LEVEL + RAIN_LEVEL,
        "a released owner's instance on the fallback",
    );
    stage
        .events()
        .clear_owner_parameter(rock, "surface")
        .unwrap();
    assert_level(
        stage.rest(SETTLED),
        RAIN_LEVEL * 2.0,
        "a cleared owner on the fallback",
    );
}

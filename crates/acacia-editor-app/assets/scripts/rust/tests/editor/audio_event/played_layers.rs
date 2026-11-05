//! Instruments that hold others, authored in the window and played from the file
//! they saved: a nested event under its parent's overrides, parameters and bus,
//! and a blend layer's dragged curve over the parameter's range.

use acacia_audio_editor::audio::{EventState, Fade};
use acacia_audio_editor::mixer::load_mixer;

use super::blend::{LAYERED, drag, label, line, pointer};
use super::stage::{Stage, assert_level, show_panel};
use super::*;

const STEP: &str = "project://assets/step.wav";

const CHILD_PATH: &str = "assets/audio/child.acaciadata";
const CHILD_REFERENCE: &str = "project://assets/audio/child.acaciadata";
/// An event whose level follows two parameters of its own, on a bus that would
/// be heard at half of it.
const CHILD: &str = r#"type = "acacia.audio.audioevent"
name = "child"
bus = "Music"
priority = 128
max_instances = 32
stealing = "oldest"

[[parameters]]
name = "gain"
kind = { type = "continuous", min = 0.0, max = 1.0, default = 1.0 }

[[parameters]]
name = "level"
kind = { type = "continuous", min = 0.0, max = 1.0, default = 1.0 }

[[automation]]
parameter = "gain"
target = "volume"
points = [[0.0, 0.0], [1.0, 1.0]]

[[automation]]
parameter = "level"
target = "volume"
points = [[0.0, 0.0], [1.0, 1.0]]

[instrument]
type = "single"
clip = "project://assets/step.wav"
"#;
const QUIET_MUSIC: &str =
    "type = \"AudioMixerSettings\"\n\n[[buses]]\nname = \"Music\"\nid = 1\nvolume_db = -6.0206\n";

/// The footstep event as the window turns it into a nest of the child, under an
/// override of `gain`, following the parent's `level` and bus.
fn author_nested() -> String {
    let mut editor = Documents::package_window(AUDIO_WINDOW, |session| {
        let (result, _) = session.write_asset_bytes(CHILD_PATH, CHILD.as_bytes(), "Add child");
        assert!(result.is_success(), "{result:?}");
    });
    editor.open_asset(EVENT_PATH);
    show_panel(&mut editor, "Parameters");
    for (name, default) in [("level", "0.75"), ("gain", "1")] {
        for (field, value) in [
            ("name", name),
            ("kind", "continuous"),
            ("min", "0"),
            ("max", "1"),
            ("default", default),
            ("scope", "instance"),
        ] {
            editor.type_into(&format!("sync-parameter-{field}"), value);
        }
        editor.click("sync-parameter-set");
        editor.settle("the parameter shows", |editor| {
            editor.shown("sync-parameter-list").contains(name)
        });
    }
    show_panel(&mut editor, "Instrument");
    editor.click("instrument-kind-nested");
    editor.settle("the kind changes", |editor| {
        editor.shown("instrument-kind") == "nested"
    });
    editor.type_into("nested-event", CHILD_REFERENCE);
    editor.type_into("nested-parameters", "gain=0.5");
    editor.click("nested-inherit-parameters");
    editor.settle("the parameters follow", |editor| {
        editor.shown("nested-inherits") == "follows the parent's parameters, on its own bus"
    });
    editor.click("nested-inherit-bus");
    editor.settle("the bus follows", |editor| {
        editor.shown("nested-inherits") == "follows the parent's parameters, on the parent's bus"
    });
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    editor.stop();
    saved
}

#[test]
fn a_saved_nest_plays_its_child_under_the_override_and_the_parents_parameter_and_bus() {
    const TONE: f32 = 0.8;
    let _turn = managed_session_turn();
    let saved = author_nested();

    let mut stage = Stage::with(load_mixer(QUIET_MUSIC).unwrap());
    let clip = stage.tone_clip("tone", TONE);
    let child = stage.event("child", &CHILD.replace(STEP, &clip));
    let playable = saved.replace(CHILD_REFERENCE, &child);
    let root = stage.start(&playable, 1);

    // The override, and the parent's default the child follows. The child's bus
    // would have halved this.
    assert_level(stage.rest(1_024), TONE * 0.5 * 0.75, "the nest at rest");
    let inner = stage.events().child(root).unwrap().unwrap();
    assert_eq!(stage.events().parameter(inner, "gain"), Some(0.5));
    assert_eq!(stage.events().parameter(inner, "level"), Some(0.75));

    // The parent's parameter moves what is heard, and its own value of what is
    // overridden does not reach the child.
    stage.events().set_parameter(root, "level", 0.25).unwrap();
    assert_level(stage.rest(2_048), TONE * 0.5 * 0.25, "the parent moved");
    stage.events().set_parameter(root, "gain", 1.0).unwrap();
    assert_level(stage.rest(2_048), TONE * 0.5 * 0.25, "the override holds");
    assert_eq!(stage.events().parameter(inner, "gain"), Some(0.5));

    // Stopping the parent stops what it holds.
    stage.events().stop(root, Fade::NONE).unwrap();
    stage.rest(1_024);
    stage.settle_voices(0);
    assert_eq!(stage.events().state(root), EventState::Stopped);
    assert_eq!(stage.events().state(inner), EventState::Stopped);
}

#[test]
fn a_saved_blend_is_heard_following_the_curve_dragged_in_its_panel() {
    const LAYER: f32 = 0.25;
    const BED: f32 = 0.5;
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.write_outside(EVENT_PATH, LAYERED);
    editor.open_asset(EVENT_PATH);
    show_panel(&mut editor, "Blend");
    editor.settle("the curve shows the crossfade", |editor| {
        !line(editor).is_empty()
    });

    // The surface is 400 pixels across the parameter's one unit, so this takes
    // the layer's fade in from 0.25 to 0.35.
    let to = drag(&mut editor, "blend-point-1", [40.0, 0.0]);
    pointer(&mut editor, to, false);
    editor.settle("the release commits", |editor| {
        label(editor) == "Move Curve Point"
    });
    let saved = editor.disk(EVENT_PATH);
    editor.stop();

    let mut stage = Stage::new();
    let layer = stage.tone_clip("layer", LAYER);
    let bed = stage.tone_clip("bed", BED);
    let playable = saved.replacen(STEP, &layer, 1).replacen(STEP, &bed, 1);
    let id = stage.start(&playable, 2);

    // 0.3 stood at full level before the drag, and a layer without a crossfade
    // sounds throughout.
    for (mix, gain) in [
        (0.0, 0.0),
        (0.175, 0.5),
        (0.3, 0.3 / 0.35),
        (0.5, 1.0),
        (0.875, 0.5),
        (1.0, 0.0),
    ] {
        stage.events().set_parameter(id, "mix", mix).unwrap();
        assert_level(
            stage.rest(2_048),
            BED + LAYER * gain,
            &format!("the layers at {mix}"),
        );
    }
}

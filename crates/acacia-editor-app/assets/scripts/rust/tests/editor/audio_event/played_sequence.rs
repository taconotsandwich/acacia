//! A sequence authored in the window and played from the file it saved: its
//! entries in order, its crossfades, its passes, and the step of each start.

use std::sync::Arc;

use acacia_audio_editor::audio::{EventState, Fade, Quantization};

use super::stage::{Stage, assert_holds, assert_level, parse, show_panel, tone};
use super::*;

const MODE: &str = "sequence-mode";
const STEP: &str = "project://assets/step.wav";
const LEVEL_ONE: &str = "project://assets/audio/combat.acaciadata";
const LEVEL_TWO: &str = "project://assets/audio/brick.acaciadata";
const FIRST: f32 = 0.25;
const SECOND: f32 = 0.5;
const THIRD: f32 = 0.125;
/// Frames either side of a change that a test does not hold to a level.
const EDGE: usize = 64;

const MULTI: &str = r#"# Steps in order.
type = "acacia.audio.audioevent"
name = "steps"
bus = "Master"
priority = 128
max_instances = 32
stealing = "oldest"

[instrument]
type = "multi"
clips = ["project://assets/step.wav"]
selection = "random"
"#;

/// The multi instrument as the panel saves it in this mode with these fields.
fn author(mode: &str, shown: &str, fields: &[(&str, String)]) -> String {
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.write_outside(EVENT_PATH, MULTI);
    editor.open_asset(EVENT_PATH);
    show_panel(&mut editor, "Sequence");
    editor.settle("the panel reads the instrument", |editor| {
        editor.shown(MODE) == "off"
    });
    editor.click(mode);
    editor.settle("the mode changes", |editor| {
        editor.shown(MODE).starts_with(shown)
    });
    for (field, value) in fields {
        editor.type_into(field, value);
    }
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    editor.stop();
    saved
}

/// The first sample a sound is heard at.
fn begins(heard: &[f32]) -> usize {
    heard
        .iter()
        .position(|sample| *sample > 0.001)
        .expect("something is heard")
}

#[test]
fn a_saved_continuous_sequence_is_heard_in_order_over_its_crossfades_for_each_pass() {
    const LENGTH: u32 = 9_600;
    const ENTRY: usize = 7_200;
    const CROSSFADE: usize = 2_400;
    let _turn = managed_session_turn();
    let saved = author(
        "sequence-continuous",
        "continuous",
        &[
            ("sequence-clips", format!("{STEP}\n{STEP}")),
            ("sequence-loop-count", "2".to_owned()),
            ("sequence-crossfade", "0.05 linear".to_owned()),
        ],
    );

    let mut stage = Stage::new();
    let first = stage.sound("first", &tone(FIRST, LENGTH));
    let second = stage.sound("second", &tone(SECOND, LENGTH));
    let playable = saved.replacen(STEP, &first, 1).replacen(STEP, &second, 1);
    let id = stage.start(&playable, 1);
    let heard = stage.play(36_000);
    let start = begins(&heard);
    let at = |frames: usize| start + frames;

    // Each entry starts one length less the crossfade after the one before, and
    // two passes of two entries make four.
    for (entry, level) in [FIRST, SECOND, FIRST, SECOND].into_iter().enumerate() {
        let opens = entry * ENTRY;
        let from = if entry == 0 { 0 } else { opens + CROSSFADE };
        let to = if entry == 3 {
            opens + 9_600
        } else {
            opens + ENTRY
        };
        assert_holds(&heard, at(from + EDGE)..at(to - EDGE), level, "an entry");
    }
    for entry in 1..4 {
        assert_level(
            heard[at(entry * ENTRY + CROSSFADE / 2)],
            (FIRST + SECOND) / 2.0,
            "half way across a crossfade",
        );
    }
    assert_holds(&heard, at(31_200 + EDGE)..heard.len(), 0.0, "the end");
    assert!(stage.voices().is_empty(), "{:?}", stage.voices());
    assert_eq!(stage.events().state(id), EventState::Stopped);
}

#[test]
fn a_saved_step_sequence_plays_the_next_entry_on_each_start_and_wraps() {
    let _turn = managed_session_turn();
    let saved = author(
        "sequence-step",
        "step",
        &[("sequence-clips", format!("{STEP}\n{STEP}"))],
    );

    let mut stage = Stage::new();
    let first = stage.tone_clip("first", FIRST);
    let second = stage.tone_clip("second", SECOND);
    let playable = saved.replacen(STEP, &first, 1).replacen(STEP, &second, 1);
    let definition = Arc::new(parse(&playable));
    for level in [FIRST, SECOND, FIRST, SECOND] {
        let id = stage.events().create(definition.clone()).unwrap();
        stage.events().start(id, Quantization::Immediate).unwrap();
        stage.settle_voices(1);
        assert_level(stage.rest(1_024), level, "the entry this start is on");
        stage.events().stop(id, Fade::NONE).unwrap();
        stage.rest(1_024);
        stage.settle_voices(0);
        assert_eq!(stage.events().state(id), EventState::Stopped);
    }
}

#[test]
fn a_saved_sequence_plays_its_event_entries_after_its_clips() {
    const LENGTH: usize = 4_800;
    const LATE: usize = 512;
    let _turn = managed_session_turn();
    let saved = author(
        "sequence-continuous",
        "continuous",
        &[
            ("sequence-clips", STEP.to_owned()),
            ("sequence-events", format!("{LEVEL_ONE}\n{LEVEL_TWO}")),
            ("sequence-loop-count", "1".to_owned()),
        ],
    );

    let mut stage = Stage::new();
    let clip = stage.sound("clip", &tone(FIRST, LENGTH as u32));
    let two = stage.tone_event_of("two", SECOND, LENGTH as u32);
    let three = stage.tone_event_of("three", THIRD, LENGTH as u32);
    let playable = saved
        .replace(STEP, &clip)
        .replace(LEVEL_ONE, &two)
        .replace(LEVEL_TWO, &three);
    let id = stage.start(&playable, 1);
    let heard = stage.play(5 * LENGTH);
    let start = begins(&heard);
    for (entry, level) in [FIRST, SECOND].into_iter().enumerate() {
        let from = start + entry * LENGTH + EDGE;
        assert_holds(&heard, from..from + LENGTH - 2 * EDGE, level, "an entry");
    }
    // An event's length is unknown ahead of it, so the entry after one starts once
    // it has ended, on the update that notices.
    let ended = start + 2 * LENGTH;
    let third = ended + begins(&heard[ended..]);
    assert!(
        third - ended <= LATE,
        "the last entry starts {} late",
        third - ended
    );
    assert_holds(
        &heard,
        third + EDGE..third + LENGTH - EDGE,
        THIRD,
        "an entry",
    );
    assert_holds(&heard, third + LENGTH + EDGE..heard.len(), 0.0, "the end");
    assert_eq!(stage.events().state(id), EventState::Stopped);
}

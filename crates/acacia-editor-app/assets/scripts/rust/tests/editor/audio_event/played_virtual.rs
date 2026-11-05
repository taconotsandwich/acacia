//! Virtual behaviour authored in the window and played from the file it saved:
//! the threshold typed decides who leaves, and the behaviour pressed decides what
//! a voice does about it.

use acacia_audio_editor::audio::{EventState, PlaybackState};

use super::stage::{LONG, Stage, assert_holds, assert_level, frame_of, ramp, show_panel, tone};
use super::*;

const STEP: &str = "project://assets/step.wav";
/// -40 dB is 0.01 of full level.
const ABOVE: f32 = 0.012;
const BELOW: f32 = 0.008;
/// How far from a wanted place in the sound a sample may say it is, for the
/// volume's and the voice's own ramps.
const NEAR: f32 = 512.0;

/// The footstep event, saved once for each of these behaviours.
fn author(buttons: &[(&str, &str)]) -> Vec<String> {
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.open_asset(EVENT_PATH);
    show_panel(&mut editor, "Virtual Voices");
    editor.type_into("virtual-threshold", "-40");
    let saved = buttons
        .iter()
        .map(|(button, shown)| {
            editor.click(button);
            editor.settle("the behaviour changes", |editor| {
                editor.shown("virtual-behavior") == *shown
            });
            editor.settle_status("Unsaved changes");
            editor.click(SAVE);
            editor.settle_status("Saved");
            editor.disk(EVENT_PATH)
        })
        .collect();
    editor.stop();
    saved
}

#[track_caller]
fn state_of(stage: &Stage, wanted: PlaybackState) {
    let voices = stage.voices();
    assert_eq!(voices.len(), 1, "{voices:?}");
    assert_eq!(voices[0].status.state, wanted);
}

/// Play, go below the threshold for a while, come back, and say which frame of
/// the ramp the voice returned to, and after how many frames in all.
fn away_and_back(saved: &str) -> (f32, f32) {
    const AHEAD: usize = 4_800;
    const AWAY: usize = 4_800;
    const AFTER: usize = 2_048;
    let mut stage = Stage::new();
    let sound = stage.sound("ramp", &ramp());
    let id = stage.start(&saved.replace(STEP, &sound), 1);
    let heard = stage.rest(AHEAD);
    assert!(
        (frame_of(heard, 1.0) - AHEAD as f32).abs() < NEAR,
        "{heard}"
    );
    state_of(&stage, PlaybackState::Playing);

    // Above the threshold the voice stays, at the volume it was told.
    stage.events().set_volume(id, ABOVE).unwrap();
    let held = stage.rest(AWAY);
    state_of(&stage, PlaybackState::Playing);
    let there = frame_of(held, ABOVE);
    assert!(
        (there - (AHEAD + AWAY) as f32).abs() < NEAR,
        "a voice over its threshold keeps playing, heard at {there}"
    );

    // Below it the voice leaves the mix.
    stage.events().set_volume(id, BELOW).unwrap();
    stage.rest(1_024);
    state_of(&stage, PlaybackState::Virtualized);
    let away = stage.play(AWAY);
    assert_holds(&away, 0..AWAY, 0.0, "a voice below its threshold");

    stage.events().set_volume(id, 1.0).unwrap();
    let back = frame_of(stage.rest(AFTER), 1.0);
    state_of(&stage, PlaybackState::Playing);
    assert_eq!(stage.events().state(id), EventState::Playing);
    (back, (AHEAD + 2 * AWAY + 1_024 + AFTER) as f32)
}

#[test]
fn a_saved_virtual_behaviour_decides_where_a_voice_returns_to() {
    const AFTER: f32 = 2_048.0;
    let _turn = managed_session_turn();
    let saved = author(&[
        ("virtual-from-beginning", "resume from the clip's start"),
        ("virtual-from-elapsed", "resume where the clip would be"),
        ("virtual-continue", "keep the clip's place while silent"),
    ]);
    let [beginning, elapsed, runs] = saved.as_slice() else {
        panic!("three behaviours saved");
    };

    let (back, _) = away_and_back(beginning);
    assert!((back - AFTER).abs() < NEAR, "rewound to {back}");

    for (saved, what) in [(elapsed, "elapsed"), (runs, "continue")] {
        let (back, total) = away_and_back(saved);
        assert!((back - total).abs() < NEAR, "{what}: {back} of {total}");
    }
}

#[test]
fn a_saved_kill_ends_a_voice_below_its_threshold_for_good() {
    const LEVEL: f32 = 0.5;
    let _turn = managed_session_turn();
    let saved = author(&[("virtual-kill", "stop for good")]);

    let mut stage = Stage::new();
    let sound = stage.sound("tone", &tone(LEVEL, LONG));
    let id = stage.start(&saved[0].replace(STEP, &sound), 1);
    assert_level(stage.rest(1_024), LEVEL, "the voice before it leaves");

    // Over the threshold it stays.
    stage.events().set_volume(id, ABOVE).unwrap();
    assert_level(stage.rest(4_096) / ABOVE, LEVEL, "over the threshold");
    stage.events().set_volume(id, BELOW).unwrap();
    stage.rest(4_096);
    stage.settle_voices(0);
    let after = stage.play(4_096);
    assert_holds(&after, 0..after.len(), 0.0, "a killed voice");
    assert_eq!(stage.events().state(id), EventState::Stopped);
}

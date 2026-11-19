//! Parameters, automation, modulators and limits authored in the window and played
//! from the file they saved: what each does to the samples, and to what plays.

use std::f32::consts::TAU;

use acacia_audio_editor::audio::{AudioEventId, EventState, Fade, Quantization};

use super::*;
use crate::audio_authoring::audio_event::stage::{
    EDGE, Stage, assert_follows, assert_level, frame_of, ramp,
};

const STEP: &str = "project://assets/step.wav";
const POINTS: &str = "sync-automation-points";
const AUTOMATION: &str = "sync-automation-list";
const PARAMETERS: &str = "sync-parameter-list";
const MODULATORS: &str = "sync-modulator-list";
/// A curve as the panel writes it, `0:1, 2:0.5`.
fn points_of(text: &str) -> Vec<(f32, f32)> {
    text.split(',')
        .map(|point| {
            let (input, output) = point.split_once(':').unwrap();
            (
                input.trim().parse().unwrap(),
                output.trim().parse().unwrap(),
            )
        })
        .collect()
}

/// The curve's value at `input`, moving between points along `shape`.
fn along(points: &[(f32, f32)], input: f32, shape: fn(f32) -> f32) -> f32 {
    let span = points.windows(2).find(|span| input <= span[1].0).unwrap();
    let across = (input - span[0].0) / (span[1].0 - span[0].0);
    span[0].1 + (span[1].1 - span[0].1) * shape(across.max(0.0))
}

fn begins(heard: &[f32]) -> usize {
    heard
        .iter()
        .position(|sample| *sample > 0.001)
        .expect("something is heard")
}

fn set_points(document: &mut EventDocument, points: &str, shown: &str) {
    document.type_into(POINTS, points);
    document.click("sync-automation-set");
    document.settle_shown(AUTOMATION, shown);
}

/// Stop `id` and wait until `voices` voices remain.
fn stop(stage: &mut Stage, id: AudioEventId, voices: usize) {
    stage.events().stop(id, Fade::NONE).unwrap();
    stage.rest(1_024);
    stage.settle_voices(voices);
}

#[test]
fn a_saved_parameter_is_heard_along_the_curve_the_panel_shows() {
    const LEVEL: f32 = 0.8;
    let _turn = managed_session_turn();
    let mut document = EventDocument::open();
    document.show_panel("Parameters");
    document.set_parameter(&[
        ("name", "gain"),
        ("kind", "continuous"),
        ("min", "0"),
        ("max", "1"),
        ("default", "0.5"),
        ("scope", "instance"),
    ]);
    document.settle_shown(PARAMETERS, "gain: continuous");
    document.show_panel("Automation");
    document.add_automation("gain", "volume");
    document.settle_shown(AUTOMATION, "0: gain -> volume");
    set_points(&mut document, "0:0, 0.5:0.25, 1:1", "linear, 3 points");

    // What was typed, moved by hand, and what the panel then says of it.
    let typed = document.disk();
    document.drag("sync-curve-point-1", [-40.0, -30.0]);
    document.settle_changed(&typed);
    document.settle_absent(POINTS, "0:0, 0.5:0.25, 1:1");
    let points = points_of(&document.shown(POINTS));
    assert_ne!(points[1], (0.5, 0.25), "the drag moved the point");
    let linear = document.disk();
    document.click("sync-automation-s-curve");
    document.settle_shown(AUTOMATION, "s-curve, 3 points");
    let curved = document.disk();
    document.stop();

    let mut stage = Stage::new();
    let clip = stage.tone_clip("tone", LEVEL);
    type Shaped<'a> = (&'a String, fn(f32) -> f32);
    let shapes: [Shaped<'_>; 2] = [
        (&linear, |across| across),
        (&curved, |across| across * across * (3.0 - 2.0 * across)),
    ];
    for (saved, shape) in shapes {
        let id = stage.start(&saved.replace(STEP, &clip), 1);
        assert_level(
            stage.rest(2_048),
            LEVEL * along(&points, 0.5, shape),
            "the default",
        );
        for input in [0.0, 0.25, 0.4, 0.75, 1.0] {
            stage.events().set_parameter(id, "gain", input).unwrap();
            assert_level(
                stage.rest(2_048),
                LEVEL * along(&points, input, shape),
                &format!("gain at {input}"),
            );
        }
        stop(&mut stage, id, 0);
    }
}

#[test]
fn a_saved_label_is_heard_at_its_whole_value() {
    const LEVEL: f32 = 0.8;
    let _turn = managed_session_turn();
    let mut document = EventDocument::open();
    document.show_panel("Parameters");
    document.set_parameter(&[
        ("name", "surface"),
        ("kind", "labeled"),
        ("labels", "Grass\nStone\nSand"),
        ("default", "Stone"),
    ]);
    document.settle_shown(PARAMETERS, "surface: labeled");
    document.show_panel("Automation");
    document.add_automation("surface", "volume");
    document.settle_shown(POINTS, "0:1, 2:1");
    set_points(&mut document, "0:0.25, 1:0.5, 2:1", "linear, 3 points");
    let saved = document.disk();
    document.stop();

    let mut stage = Stage::new();
    let clip = stage.tone_clip("tone", LEVEL);
    let id = stage.start(&saved.replace(STEP, &clip), 1);
    assert_level(stage.rest(2_048), LEVEL * 0.5, "the default label");
    for (label, gain) in [("Sand", 1.0), ("Grass", 0.25), ("Stone", 0.5)] {
        stage
            .events()
            .set_parameter_label(id, "surface", label)
            .unwrap();
        assert_level(stage.rest(2_048), LEVEL * gain, label);
        assert_eq!(stage.events().parameter_label(id, "surface"), Some(label));
    }
    assert!(
        stage
            .events()
            .set_parameter_label(id, "surface", "Mud")
            .is_err()
    );
}

#[test]
fn a_saved_global_parameter_moves_the_rate_of_what_plays_and_of_what_comes_after() {
    let _turn = managed_session_turn();
    let mut document = EventDocument::open();
    document.show_panel("Parameters");
    document.set_parameter(&[
        ("name", "speed"),
        ("kind", "continuous"),
        ("min", "0"),
        ("max", "1"),
        ("default", "0"),
        ("scope", "global"),
    ]);
    document.settle_shown(PARAMETERS, "speed: continuous");
    document.show_panel("Automation");
    document.add_automation("speed", "playback_rate");
    document.settle_shown(AUTOMATION, "0: speed -> playback_rate");
    set_points(&mut document, "0:1, 1:2", "linear, 2 points");
    let saved = document.disk();
    document.stop();

    fn rate(stage: &mut Stage) -> f32 {
        stage.rest(1_024);
        let heard = stage.play(1_024);
        (frame_of(heard[1_023], 1.0) - frame_of(heard[0], 1.0)) / 1_023.0
    }
    let near = |heard: f32, wanted: f32| {
        assert!((heard - wanted).abs() < 0.01, "{heard} wanted {wanted}");
    };
    let mut stage = Stage::new();
    let clip = stage.sound("ramp", &ramp());
    let playable = saved.replace(STEP, &clip);
    let first = stage.start(&playable, 1);
    near(rate(&mut stage), 1.0);
    stage.events().set_global_parameter("speed", 0.5).unwrap();
    near(rate(&mut stage), 1.5);
    stage.events().set_global_parameter("speed", 1.0).unwrap();
    near(rate(&mut stage), 2.0);
    stop(&mut stage, first, 0);

    // The value belongs to the game, so the next instance starts at it.
    stage.start(&playable, 1);
    near(rate(&mut stage), 2.0);
}

#[test]
fn a_saved_lfo_is_heard_swinging_over_its_range_from_its_phase() {
    const LEVEL: f32 = 0.8;
    let _turn = managed_session_turn();
    let mut document = EventDocument::open();
    document.show_panel("Modulators");
    document.type_into("sync-modulator-target", "volume");
    document.type_into("sync-modulator-frequency", "10");
    document.type_into("sync-modulator-phase", "0.25");
    document.type_into("sync-modulator-min", "0.5");
    document.click("sync-modulator-add");
    document.settle_shown(
        MODULATORS,
        "0: lfo sine 10 Hz, 0.5 to 1 -> volume, multiply",
    );
    let saved = document.disk();
    document.stop();

    let mut stage = Stage::new();
    let clip = stage.tone_clip("tone", LEVEL);
    stage.start(&saved.replace(STEP, &clip), 1);
    let heard = stage.play(12_000);
    let start = begins(&heard);
    // The cycle rises from the bottom of the range, and a quarter of it is the middle.
    let wanted = |frame: usize| {
        let cycles = frame as f32 * 10.0 / 48_000.0 + 0.25;
        LEVEL * (0.75 - 0.25 * (TAU * cycles).cos())
    };
    assert_follows(&heard, start, 9_600, wanted);
}

/// The fixture as the window gives it an envelope of a tenth of a second's attack,
/// a twentieth's hold, a tenth's decay to half, and a tenth's release.
fn author_envelope() -> String {
    let mut document = EventDocument::open();
    document.show_panel("Modulators");
    document.type_into("sync-modulator-target", "volume");
    document.type_into("sync-modulator-source", "ahdsr");
    document
        .editor
        .settle("the envelope's fields show", |editor| {
            EventDocument::visible(editor, "sync-modulator-sustain-field")
        });
    for (field, value) in [
        ("attack", "0.1"),
        ("hold", "0.05"),
        ("decay", "0.1"),
        ("sustain", "0.5"),
        ("release", "0.1"),
    ] {
        document.type_into(&format!("sync-modulator-{field}"), value);
    }
    document.click("sync-modulator-add");
    document.settle_shown(MODULATORS, "0: ahdsr -> volume, multiply");
    let saved = document.disk();
    document.stop();
    saved
}

/// The envelope at `frame` from its start, of a sound at `level`.
fn rising(level: f32, frame: usize) -> f32 {
    let frame = frame as f32;
    level
        * if frame < 4_800.0 {
            frame / 4_800.0
        } else if frame < 7_200.0 {
            1.0
        } else if frame < 12_000.0 {
            1.0 - 0.5 * (frame - 7_200.0) / 4_800.0
        } else {
            0.5
        }
}

#[test]
fn a_saved_envelope_is_heard_through_its_stages_and_starts_again_when_told() {
    const LEVEL: f32 = 0.8;
    const SUSTAIN: f32 = LEVEL * 0.5;
    const RELEASE: usize = 4_800;
    const NOTICE: usize = 256;
    let _turn = managed_session_turn();
    let saved = author_envelope();

    let mut stage = Stage::new();
    let clip = stage.tone_clip("tone", LEVEL);
    let playable = saved.replace(STEP, &clip);
    let id = stage.start(&playable, 1);
    let heard = stage.play(15_000);
    let start = begins(&heard);
    assert_follows(&heard, start, 14_000, |frame| rising(LEVEL, frame));

    // A second instance has an envelope of its own, whatever the first has reached.
    let second = stage.start(&playable, 2);
    let heard = stage.play(4_800 + NOTICE);
    let from = begins(
        &heard
            .iter()
            .map(|sample| sample - SUSTAIN)
            .collect::<Vec<_>>(),
    );
    assert!(from < NOTICE, "the second started {from} frames in");
    assert_follows(&heard, from, 4_800 - NOTICE, |frame| {
        SUSTAIN + rising(LEVEL, frame)
    });
    stop(&mut stage, second, 1);

    // Key off releases from where the envelope stands, down to silence, and the
    // voice plays on.
    stage.events().key_off(id).unwrap();
    let heard = stage.play(RELEASE + 2 * NOTICE);
    let silent = heard
        .iter()
        .position(|sample| *sample < 0.001)
        .expect("the release ends");
    assert!(
        silent.abs_diff(RELEASE) <= NOTICE,
        "the release took {silent} frames"
    );
    let released = silent.saturating_sub(RELEASE);
    assert_follows(&heard, released, RELEASE - EDGE, |frame| {
        SUSTAIN * (1.0 - frame as f32 / RELEASE as f32)
    });
    assert_level(*heard.last().unwrap(), 0.0, "the end of the release");
    assert_eq!(stage.events().state(id), EventState::Playing);
    assert_eq!(stage.voices().len(), 1);

    // A retrigger runs it again from the start, on the voice that is playing.
    let handle = stage.events().modulator_handle(id, 0).unwrap().unwrap();
    stage.events().restart_modulator(handle).unwrap();
    let heard = stage.play(15_000);
    let again = begins(&heard);
    assert!(again < NOTICE, "the retrigger took {again} frames");
    assert_follows(&heard, again, 14_000, |frame| rising(LEVEL, frame));

    // Releasing through the handle is a key off, and a new start begins afresh.
    stage.events().release_modulator(handle).unwrap();
    assert_level(stage.rest(RELEASE + 2 * NOTICE), 0.0, "the handle released");
    stop(&mut stage, id, 0);
    stage.events().start(id, Quantization::Immediate).unwrap();
    stage.settle_voices(1);
    let heard = stage.play(15_000);
    let afresh = begins(&heard);
    assert_follows(&heard, afresh, 14_000, |frame| rising(LEVEL, frame));
}

/// The fixture as the concurrency panel limits it.
fn author_limit(stealing: &str) -> String {
    let mut document = EventDocument::open();
    document.show_panel("Concurrency");
    document.settle_shown("sync-concurrency-stealing", "none");
    let opened = document.disk();
    document.type_into("sync-concurrency-max-instances", "2");
    document.type_into("sync-concurrency-stealing", stealing);
    document.click("sync-concurrency-set");
    document.settle_changed(&opened);
    let saved = document.disk();
    document.stop();
    saved
}

#[test]
fn a_saved_limit_refuses_what_goes_over_it() {
    const LEVEL: f32 = 0.25;
    let _turn = managed_session_turn();
    let saved = author_limit("none");

    let mut stage = Stage::new();
    let clip = stage.tone_clip("tone", LEVEL);
    let playable = saved.replace(STEP, &clip);
    let first = stage.start(&playable, 1);
    stage.start(&playable, 2);
    assert_level(stage.rest(1_024), 2.0 * LEVEL, "two at the limit");

    let refused = stage.create(&playable);
    assert!(
        stage
            .events()
            .start(refused, Quantization::Immediate)
            .is_err()
    );
    assert_level(stage.rest(1_024), 2.0 * LEVEL, "the third is not heard");
    assert_eq!(stage.voices().len(), 2);
    assert_eq!(stage.events().state(first), EventState::Playing);

    // A place freed is a place to be had.
    stop(&mut stage, first, 1);
    assert_level(stage.rest(1_024), LEVEL, "one left");
    stage.start(&playable, 2);
    assert_level(stage.rest(1_024), 2.0 * LEVEL, "the place is taken");
}

#[test]
fn a_saved_limit_steals_from_the_oldest() {
    const APART: usize = 1_024;
    let _turn = managed_session_turn();
    let saved = author_limit("oldest");

    let mut stage = Stage::new();
    let clip = stage.sound("ramp", &ramp());
    let playable = saved.replace(STEP, &clip);
    let oldest = stage.start(&playable, 1);
    stage.rest(APART);
    let middle = stage.start(&playable, 2);
    stage.rest(APART);
    let newest = stage.create(&playable);
    stage
        .events()
        .start(newest, Quantization::Immediate)
        .unwrap();
    // The ramps add up to their places in the sound: the middle one's, ahead by the
    // time between them, and the newest's. The oldest would be further on still.
    const PLAYED: usize = 256;
    let sum = frame_of(stage.rest(PLAYED), 1.0);
    let wanted = (APART + 2 * PLAYED) as f32;
    assert!((sum - wanted).abs() < 256.0, "heard {sum}, wanted {wanted}");
    assert_eq!(stage.events().state(oldest), EventState::Stopped);
    assert_eq!(stage.events().state(middle), EventState::Playing);
    assert_eq!(stage.events().state(newest), EventState::Playing);
    assert_eq!(stage.voices().len(), 2);
}

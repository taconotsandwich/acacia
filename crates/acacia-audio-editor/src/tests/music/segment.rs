//! Cues typed on the local grid against the lines the runtime's grid computes:
//! in numbers, and on the output of the engine the saved document plays in.

use std::sync::Arc;

use acacia_audio::{AudioBankAsset, AudioEventDefinition, AudioState, Quantization};
use acacia_audio_device::{event::tempo::SegmentCues, event::tempo::TimelineTempo};
use acacia_script_rs::editor::AssetId;

use super::super::fields::{holds_voices, refusal};
use super::super::segment::{
    BEAT_UNIT, BEATS_PER_BAR, BPM, ENTRY, EXIT, GRID_OFF, GRID_ON, OFFSET, apply_click, apply_text,
    parse_cue,
};
use super::super::timeline::{MARKERS, apply_text as timeline_text};
use super::super::transitions::apply_rows;
use super::schedule::every_instrument;
use super::{Stage, authored, event_playing, parse};

const TICKS: u16 = 480;
const RATE: f64 = 48_000.0;
/// Past the grid's first line, so the next one is the one the cue names.
const LEAD: usize = 9_600;
const CLIP_FRAMES: u32 = 32_700;

fn tempo(bpm: f64, beats_per_bar: u8, offset_seconds: f64) -> TimelineTempo {
    TimelineTempo {
        bpm,
        beats_per_bar,
        offset_seconds,
        ..Default::default()
    }
}

/// Type a grid into the panel's fields.
fn local_grid(event: &mut AudioEventDefinition, bpm: &str, beats_per_bar: &str, offset: &str) {
    apply_click(event, GRID_ON).unwrap();
    apply_text(event, BPM, bpm).unwrap();
    apply_text(event, BEATS_PER_BAR, beats_per_bar).unwrap();
    apply_text(event, OFFSET, offset).unwrap();
}

#[test]
fn a_cue_on_the_grid_is_the_line_the_runtime_computes() {
    let grids = [
        tempo(90.0, 4, 0.0),
        tempo(120.0, 3, 0.25),
        TimelineTempo {
            beat_unit: 8,
            ..tempo(140.0, 7, 0.1)
        },
    ];
    for grid in grids {
        for (word, line) in [
            ("beat", Quantization::NextBeat),
            ("bar", Quantization::NextBar),
        ] {
            let length = grid.line_seconds(line, TICKS).unwrap();
            for number in 1..=16u32 {
                let text = format!("{word} {number}");
                let cue = parse_cue("cue", &text, Some(&grid)).unwrap();
                let expected = grid.offset_seconds + f64::from(number - 1) * length;
                assert_eq!(cue, expected, "{text} of {grid:?}");
                assert_eq!(
                    grid.next_line_seconds(cue, line, TICKS),
                    Some(cue),
                    "{text} of {grid:?} is a line of its grid"
                );
            }
        }
        // A beat inside a bar is the beat line that many past the bar's line.
        let bar = parse_cue("cue", "bar 3", Some(&grid)).unwrap();
        let second = parse_cue("cue", "bar 3 beat 2", Some(&grid)).unwrap();
        let line = grid
            .next_line_seconds(bar + 0.001, Quantization::NextBeat, TICKS)
            .unwrap();
        assert!((second - line).abs() < 1e-9, "{second} is not {line}");
    }
}

#[test]
fn the_saved_cues_are_seconds_on_the_grid_saved_beside_them() {
    let text = authored(&event_playing("one"), |event| {
        local_grid(event, "120", "3", "0.25");
        apply_text(event, BEAT_UNIT, "8").unwrap();
        apply_text(event, ENTRY, "bar 2").unwrap();
        apply_text(event, EXIT, "bar 3 beat 2").unwrap();
    });
    assert!(text.starts_with("# Authored by hand.\n"), "{text}");
    assert!(text.contains("max_instances = 32"), "{text}");
    let timeline = parse(&text).timeline;
    assert_eq!(
        timeline.tempo,
        Some(TimelineTempo {
            bpm: 120.0,
            beats_per_bar: 3,
            beat_unit: 8,
            offset_seconds: 0.25,
        })
    );
    assert_eq!(
        timeline.cues,
        Some(SegmentCues {
            entry_seconds: 1.75,
            exit_seconds: Some(3.75),
        })
    );

    // A changed grid does not move a cue, which stays where it was heard.
    let text = authored(&text, |event| {
        apply_text(event, BPM, "90").unwrap();
        apply_click(event, GRID_OFF).unwrap();
    });
    let timeline = parse(&text).timeline;
    assert_eq!(timeline.tempo, None);
    assert_eq!(timeline.cues.unwrap().entry_seconds, 1.75);
}

#[test]
fn a_segment_back_at_its_start_and_end_holds_no_cues_and_no_grid() {
    let plain = event_playing("one");
    let text = authored(&plain, |event| {
        local_grid(event, "90", "4", "0");
        apply_text(event, ENTRY, "0.5").unwrap();
        apply_text(event, EXIT, "1").unwrap();
    });
    assert!(text.contains("entry_seconds"), "{text}");
    let text = authored(&text, |event| {
        apply_text(event, ENTRY, "").unwrap();
        apply_text(event, EXIT, " ").unwrap();
        apply_click(event, GRID_OFF).unwrap();
    });
    let timeline = parse(&text).timeline;
    assert_eq!((timeline.cues, timeline.tempo), (None, None));
    assert!(!text.contains("seconds"), "{text}");
    assert!(!text.contains("bpm"), "{text}");
    assert!(text.starts_with("# Authored by hand.\n"), "{text}");
}

#[test]
fn what_the_panel_cannot_read_leaves_the_event_as_it_was() {
    let grid = tempo(120.0, 4, 0.0);
    assert!(
        parse_cue("cue", "bar 2", None)
            .unwrap_err()
            .message
            .contains("local grid")
    );
    for text in [
        "bar 0",
        "beat x",
        "bar 2 beat",
        "bar 2 bar 3",
        "soon",
        "inf",
    ] {
        assert!(parse_cue("cue", text, Some(&grid)).is_err(), "{text}");
    }
    assert!(parse_cue("cue", "bar 2", Some(&tempo(0.0, 4, 0.0))).is_err());

    let mut event = parse(&event_playing("one"));
    let before = event.clone();
    assert!(apply_text(&mut event, EXIT, "bar 2").is_err());
    assert!(apply_text(&mut event, BEATS_PER_BAR, "many").is_err());
    assert!(apply_text(&mut event, BPM, "fast").is_err());
    assert_eq!(event, before);
}

#[test]
fn what_the_runtime_refuses_the_note_says_and_the_save_refuses() {
    let refused = |edit: fn(&mut AudioEventDefinition), word: &str| {
        let mut event = parse(&event_playing("one"));
        edit(&mut event);
        assert!(refusal(&event).contains(word), "{}", refusal(&event));
    };
    refused(
        |event| {
            apply_text(event, ENTRY, "1").unwrap();
            apply_text(event, EXIT, "0.5").unwrap();
        },
        "exit_seconds",
    );
    refused(
        |event| apply_text(event, ENTRY, "-1").unwrap(),
        "entry_seconds",
    );
    refused(|event| apply_text(event, BPM, "0").unwrap(), "bpm");
    refused(
        |event| apply_text(event, BEATS_PER_BAR, "0").unwrap(),
        "beats_per_bar",
    );
    refused(
        |event| apply_text(event, OFFSET, "-0.5").unwrap(),
        "offset_seconds",
    );
}

#[test]
fn an_instrument_without_voices_keeps_its_timeline_as_the_runtime_has_it() {
    let base = parse(&event_playing("one"));
    for instrument in every_instrument() {
        let mut event = base.clone();
        event.instrument = instrument.clone();
        let mut timed = event.clone();
        timed.timeline.tempo = Some(TimelineTempo::default());
        let refused = timed.validate().is_err();
        assert_eq!(!holds_voices(&instrument), refused, "{instrument:?}");
        let before = event.clone();
        assert_eq!(
            apply_text(&mut event, ENTRY, "1").is_err(),
            refused,
            "{instrument:?}"
        );
        assert_eq!(
            apply_click(&mut event, GRID_ON).is_err(),
            refused,
            "{instrument:?}"
        );
        if refused {
            assert_eq!(event, before, "{instrument:?}");
        }
    }
}

#[test]
fn a_saved_grid_lands_a_jump_on_the_sample_its_cue_names() {
    let cases = [
        ("90", "4", "0", "next_beat", "beat 2", 32_000),
        ("480", "3", "0.125", "next_bar", "bar 2", 24_000),
    ];
    for (bpm, beats_per_bar, offset, at, cue, boundary) in cases {
        let mut stage = Stage::new();
        let clip = stage.ramp("segment", CLIP_FRAMES);
        let text = authored(&event_playing(&clip), |event| {
            local_grid(event, bpm, beats_per_bar, offset);
            timeline_text(event, MARKERS, "0.02 out").unwrap();
            let row = format!("to-out -> marker out, at={at}, fade=0");
            apply_rows(event, &row).unwrap();
        });
        let saved = parse(&text).timeline.tempo.unwrap();
        let seconds = parse_cue("cue", cue, Some(&saved)).unwrap();
        assert_eq!((seconds * RATE).round() as usize, boundary, "{cue}");

        let id = stage.play(&text);
        stage.render(LEAD);
        stage
            .events()
            .trigger_transition(id, "to-out", None)
            .unwrap();
        stage.update();
        let status = stage.events().transition_status(id).unwrap().unwrap();
        assert_eq!(status.start_sample, Some(boundary as u64), "{cue}");

        stage.render(boundary + 64 - LEAD);
        assert_eq!(stage.first_jump(0), (boundary, 960), "{cue}");
    }
}

#[test]
fn saved_exit_and_entry_cues_hand_over_on_the_samples_their_grids_name() {
    let mut stage = Stage::new();
    let clip = stage.ramp("segment", CLIP_FRAMES);
    let destination = authored(&event_playing(&clip), |event| {
        local_grid(event, "480", "4", "0");
        apply_text(event, ENTRY, "beat 2").unwrap();
    });
    let bank = stage.bank;
    stage
        .app
        .world
        .resource::<AudioState>()
        .banks()
        .insert(
            bank,
            "destination",
            AudioBankAsset::Event(AssetId::new(), Arc::new(parse(&destination))),
        )
        .unwrap();
    let reference = format!("bank:{}/destination", bank.0);
    let source = authored(&event_playing(&clip), |event| {
        local_grid(event, "240", "2", "0");
        apply_text(event, EXIT, "bar 2").unwrap();
        let row = format!("to-destination -> event {reference}, sync=exit_cue, fade=0");
        apply_rows(event, &row).unwrap();
    });
    let timeline = parse(&source).timeline;
    assert_eq!(timeline.cues.unwrap().exit_seconds, Some(0.5));
    let entry = parse(&destination).timeline.cues.unwrap().entry_seconds;
    assert_eq!(entry, 0.125);

    let id = stage.play(&source);
    stage.render(LEAD);
    stage
        .events()
        .trigger_transition(id, "to-destination", None)
        .unwrap();
    stage.update();
    let status = stage.events().transition_status(id).unwrap().unwrap();
    assert_eq!(status.start_sample, Some(24_000));

    stage.render(24_064 - LEAD);
    assert_eq!(stage.heard[23_999], 23_999);
    assert_eq!(stage.first_jump(0), (24_000, 6_000));
}

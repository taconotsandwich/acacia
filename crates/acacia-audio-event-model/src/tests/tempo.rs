use super::*;
use crate::Timeline;

const TICKS: u16 = 480;

#[test]
fn grid_lines_follow_the_tempo_and_signature() {
    let tempo = TimelineTempo::default();
    assert_eq!(tempo.line_seconds(Quantization::Immediate, TICKS), None);
    assert_eq!(tempo.line_seconds(Quantization::NextBeat, TICKS), Some(0.5));
    assert_eq!(tempo.line_seconds(Quantization::NextBar, TICKS), Some(2.0));
    assert_eq!(tempo.line_seconds(Quantization::NextEighthNote, TICKS), Some(0.25));
    let waltz = TimelineTempo {
        bpm: 60.0,
        beats_per_bar: 3,
        ..TimelineTempo::default()
    };
    assert_eq!(waltz.line_seconds(Quantization::NextBar, TICKS), Some(3.0));
    assert_eq!(waltz.line_seconds(Quantization::NextBeat, TICKS), Some(1.0));
}

#[test]
fn the_next_line_counts_from_the_grid_offset() {
    let tempo = TimelineTempo {
        offset_seconds: 0.25,
        ..TimelineTempo::default()
    };
    for (seconds, line) in [(0.0, 0.25), (0.25, 0.25), (0.5, 0.75), (0.75, 0.75), (2.0, 2.25)] {
        assert_eq!(
            tempo.next_line_seconds(seconds, Quantization::NextBeat, TICKS),
            Some(line),
            "after {seconds}"
        );
    }
    assert_eq!(tempo.next_line_seconds(1.0, Quantization::Immediate, TICKS), None);
}

#[test]
fn a_timeline_tempo_needs_a_positive_bpm_and_signature() {
    let timeline = |tempo| Timeline {
        tempo: Some(tempo),
        ..Timeline::default()
    };
    timeline(TimelineTempo::default())
        .validate()
        .expect("the default grid is valid");
    for (tempo, field) in [
        (
            TimelineTempo {
                bpm: 0.0,
                ..TimelineTempo::default()
            },
            "tempo.bpm",
        ),
        (
            TimelineTempo {
                bpm: f64::INFINITY,
                ..TimelineTempo::default()
            },
            "tempo.bpm",
        ),
        (
            TimelineTempo {
                beat_unit: 0,
                ..TimelineTempo::default()
            },
            "tempo.beats_per_bar",
        ),
        (
            TimelineTempo {
                offset_seconds: -1.0,
                ..TimelineTempo::default()
            },
            "tempo.offset_seconds",
        ),
    ] {
        let error = timeline(tempo).validate().unwrap_err();
        assert!(error.to_string().contains(field), "{error}");
    }
}

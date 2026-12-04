//! What a replay accepts from a stream's recorded rate observations.

use acacia_audio_capture_api::{RecordedStream, RecordedStreamEvent};

use super::validate;

fn format() -> RecordedStream {
    RecordedStream {
        id: 1,
        sample_rate: 48_000,
        channels: 2,
        capacity_frames: 1024,
        decoded_capacity_frames: 1024,
        claimed_cursor: None,
    }
}

fn rate(source_rate: f64, result: f64) -> RecordedStreamEvent {
    RecordedStreamEvent::Rate {
        source_rate,
        frames: 64,
        output_rate: 48_000,
        dsp_sample: 0,
        maximum: 4.0,
        result,
    }
}

#[test]
fn a_rate_observation_needs_positive_finite_rates() {
    validate(&rate(48_000.0, 1.0), format()).unwrap();
    for event in [
        rate(0.0, 1.0),
        rate(-48_000.0, 1.0),
        rate(f64::NAN, 1.0),
        rate(48_000.0, 0.0),
    ] {
        assert!(validate(&event, format()).is_err(), "{event:?}");
    }
}

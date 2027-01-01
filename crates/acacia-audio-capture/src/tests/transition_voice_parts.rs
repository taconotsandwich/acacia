//! The parts of a recorded voice a replay checks on their own: its
//! time-stretch stream routes and its reverb sends.

use acacia_audio_capture_api::RecordedFade;
use acacia_audio_core::AudioError;
use acacia_audio_effects::CurveShape;
use acacia_audio_spatial::MAX_REVERB_BUSES;

use super::streams::validate as validate_routes;
use super::{RecordedReverbSends, RecordedStreamRoute};
use crate::RecordedSource;

fn reason(result: Result<(), AudioError>) -> &'static str {
    match result {
        Err(AudioError::InvalidParameter { reason, .. }) => reason,
        Err(error) => panic!("refused for another reason: {error:?}"),
        Ok(()) => panic!("accepted"),
    }
}

fn oscillator() -> RecordedSource {
    RecordedSource::Oscillator {
        options: Default::default(),
    }
}

#[test]
fn a_voice_with_no_stream_route_needs_no_stream() {
    validate_routes([None, None], &oscillator()).unwrap();
    assert_eq!(
        reason(validate_routes(
            [Some(RecordedStreamRoute::Source), None],
            &oscillator()
        )),
        "time-stretch route requires its recorded stream"
    );
    assert_eq!(
        reason(validate_routes(
            [Some(RecordedStreamRoute::Source), Some(RecordedStreamRoute::Source)],
            &oscillator()
        )),
        "duplicate time-stretch stream route"
    );
}

fn fade(current: f32, target: f32, start: f32) -> RecordedFade {
    RecordedFade {
        current,
        target,
        active: true,
        shape: CurveShape::Linear,
        start,
        elapsed: 10,
        duration: 100,
    }
}

fn sends(fade: RecordedFade) -> RecordedReverbSends {
    let mut fades = [RecordedFade { active: false, ..fade }; MAX_REVERB_BUSES];
    fades[0] = fade;
    RecordedReverbSends {
        level: 1.0,
        sends: [None; MAX_REVERB_BUSES],
        fades,
        fade_seconds: [0.0; MAX_REVERB_BUSES],
        drain_frames: [None; MAX_REVERB_BUSES],
    }
}

#[test]
fn a_reverb_fade_may_rise_from_silence_part_way_through() {
    sends(fade(0.0, 0.5, 0.25)).validate().unwrap();
    sends(fade(0.5, 0.0, 0.0)).validate().unwrap();
    for (current, target, start) in [(-0.1, 0.5, 0.0), (0.0, -0.5, 0.0), (0.0, 0.5, -0.25)] {
        assert_eq!(
            reason(sends(fade(current, target, start)).validate()),
            "invalid recorded reverb fade",
            "{current} {target} {start}"
        );
    }
}

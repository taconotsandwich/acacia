use super::*;
use crate::{EventCommand, SwitchCase, SwitchContainer};
use acacia_audio_clock::AudioFade;

fn options(tempo: f32, quality: AudioTimeStretchQuality) -> AudioTimeStretchOptions {
    AudioTimeStretchOptions {
        tempo,
        quality,
        ..AudioTimeStretchOptions::default()
    }
}

fn single() -> Instrument {
    Instrument::Single {
        clip: "audio://door".into(),
    }
}

fn nested() -> Instrument {
    Instrument::Nested {
        event: "child".into(),
        parameters: Default::default(),
        inherit_parameters: false,
        inherit_bus: false,
    }
}

fn switch() -> Instrument {
    Instrument::Switch(SwitchContainer {
        parameter: "surface".into(),
        cases: vec![SwitchCase {
            label: "grass".into(),
            event: "soft".into(),
        }],
        default_event: None,
        crossfade: AudioFade::IMMEDIATE,
        child: Default::default(),
    })
}

fn snapshot() -> Instrument {
    Instrument::Snapshot {
        snapshot: "mix".into(),
        duration_seconds: None,
    }
}

fn command() -> Instrument {
    Instrument::Command {
        command: EventCommand::SetGlobalParameter {
            parameter: "gain".into(),
            value: 0.5,
        },
    }
}

#[test]
fn a_leaf_instrument_takes_any_valid_stretch() {
    validate(&single(), options(2.0, AudioTimeStretchQuality::HighQuality)).expect("a leaf picks its quality");
    let error = validate(&single(), options(8.0, AudioTimeStretchQuality::Balanced)).unwrap_err();
    assert!(
        matches!(
            error,
            acacia_audio_core::AudioError::InvalidParameter { name: "tempo", .. }
        ),
        "{error:?}"
    );
}

#[test]
fn a_nesting_instrument_leaves_quality_to_its_leaf_events() {
    for instrument in [nested(), switch()] {
        validate(&instrument, options(2.0, AudioTimeStretchQuality::Balanced)).expect("tempo composes into the child");
        let error = validate(&instrument, options(1.0, AudioTimeStretchQuality::LowLatency)).unwrap_err();
        assert!(error.to_string().contains("belongs to its leaf events"), "{error}");
    }
}

#[test]
fn an_instrument_without_audio_takes_no_stretch() {
    for instrument in [snapshot(), command()] {
        validate(&instrument, AudioTimeStretchOptions::default()).expect("the default stretches nothing");
        let error = validate(&instrument, options(2.0, AudioTimeStretchQuality::Balanced)).unwrap_err();
        assert!(error.to_string().contains("no audio to time stretch"), "{error}");
    }
}

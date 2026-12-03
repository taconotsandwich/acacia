use super::*;
use acacia_binary::{Value, to_value};

fn invalid_event_text(error: AudioError) -> String {
    assert!(matches!(error, AudioError::InvalidEvent(_)), "{error:?}");
    error.to_string()
}

#[test]
fn instruments_tag_their_type_in_snake_case() {
    let single = Instrument::Single {
        clip: "audio://door".to_string(),
    };
    let value = to_value(&single).expect("instrument serializes");
    assert_eq!(value["type"], Value::from("single"));
    assert_eq!(value["clip"], Value::from("audio://door"));

    let scatterer = Instrument::Scatterer {
        clips: vec!["audio://drip".to_string()],
        interval_seconds: (0.5, 2.0),
        spread: 3.0,
        count: 2,
    };
    let value = to_value(&scatterer).expect("instrument serializes");
    assert_eq!(value["type"], Value::from("scatterer"));
    let round_tripped: Instrument = acacia_binary::from_value(value).expect("value decodes");
    assert_eq!(round_tripped, scatterer);
}

#[test]
fn empty_clip_lists_are_rejected() {
    let instrument = Instrument::Multi {
        clips: vec![],
        selection: SelectionMode::Sequential,
        events: Vec::new(),
        sequence: None,
    };
    let text = invalid_event_text(instrument.validate().unwrap_err());
    assert!(text.contains("clips"), "{text}");

    let instrument = Instrument::Single { clip: String::new() };
    let text = invalid_event_text(instrument.validate().unwrap_err());
    assert!(text.contains("clip"), "{text}");
}

#[test]
fn scatterer_interval_must_be_ordered_and_count_positive() {
    let instrument = Instrument::Scatterer {
        clips: vec!["audio://drip".to_string()],
        interval_seconds: (2.0, 0.5),
        spread: 0.0,
        count: 1,
    };
    let text = invalid_event_text(instrument.validate().unwrap_err());
    assert!(text.contains("interval_seconds.1"), "{text}");

    let instrument = Instrument::Scatterer {
        clips: vec!["audio://drip".to_string()],
        interval_seconds: (0.5, 2.0),
        spread: 0.0,
        count: 0,
    };
    let text = invalid_event_text(instrument.validate().unwrap_err());
    assert!(text.contains("count"), "{text}");
}

fn layered(layer: EventLayer) -> Instrument {
    Instrument::Layered { layers: vec![layer] }
}

#[test]
fn a_layer_plays_either_a_clip_or_an_event() {
    let clip = EventLayer {
        clip: "audio://hum".into(),
        ..Default::default()
    };
    let event = EventLayer {
        event: Some("events://choir".into()),
        ..Default::default()
    };
    layered(clip.clone()).validate().expect("a clip layer");
    layered(event).validate().expect("an event layer");

    let both = EventLayer {
        event: Some("events://choir".into()),
        ..clip
    };
    let text = invalid_event_text(layered(both).validate().unwrap_err());
    assert!(text.contains("layers[0].event"), "{text}");
    assert!(text.contains("either a clip or an event"), "{text}");
}

#[test]
fn only_layered_scatterer_and_continuous_sequences_follow_output_time() {
    let multi = |sequence| Instrument::Multi {
        clips: vec!["audio://a".into(), "audio://b".into()],
        selection: SelectionMode::Sequential,
        events: Vec::new(),
        sequence,
    };
    let continuous = SequenceSettings {
        mode: SequenceMode::Continuous,
        ..Default::default()
    };
    let following = [
        layered(EventLayer {
            clip: "audio://hum".into(),
            ..Default::default()
        }),
        Instrument::Scatterer {
            clips: vec!["audio://drip".into()],
            interval_seconds: (0.5, 2.0),
            spread: 0.0,
            count: 1,
        },
        multi(Some(continuous)),
    ];
    for instrument in following {
        assert!(instrument.timeline_follows_output(), "{instrument:?}");
    }
    let playhead = [
        multi(None),
        multi(Some(SequenceSettings::default())),
        Instrument::Single {
            clip: "audio://door".into(),
        },
        Instrument::Programmer { name: "speech".into() },
    ];
    for instrument in playhead {
        assert!(!instrument.timeline_follows_output(), "{instrument:?}");
    }
}

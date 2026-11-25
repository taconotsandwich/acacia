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

    let instrument = Instrument::Single {
        clip: String::new(),
    };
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

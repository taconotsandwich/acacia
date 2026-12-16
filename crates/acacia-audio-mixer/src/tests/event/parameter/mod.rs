use super::*;
use acacia_binary::{Value, to_value};

fn continuous(min: f32, max: f32, default: f32) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: "Speed".to_string(),
        kind: ParameterKind::Continuous { min, max, default },
        flags: AudioEventParameterFlags::empty(),
    }
}

fn invalid_event_text(error: AudioError) -> String {
    assert!(matches!(error, AudioError::InvalidEvent(_)), "{error:?}");
    error.to_string()
}

#[test]
fn built_in_parameters_resolve_by_name_with_their_ranges() {
    for builtin in BuiltinParameter::ALL {
        assert_eq!(
            BuiltinParameter::from_name(builtin.name()).expect("built-in name resolves"),
            builtin
        );
        let (min, max) = builtin.range();
        assert!(min < max, "{builtin:?}");
    }
    let error = BuiltinParameter::from_name("Altitude").unwrap_err();
    assert!(matches!(error, AudioError::InvalidEvent(_)), "{error:?}");
    assert!(error.to_string().contains("builtin_parameter.name"));
    assert!(error.to_string().contains("Altitude"));
    assert_eq!(BuiltinParameter::Direction.range(), (-180.0, 180.0));
    assert_eq!(BuiltinParameter::Elevation.range(), (-90.0, 90.0));
    assert_eq!(BuiltinParameter::Distance.range().0, 0.0);
    assert_eq!(BuiltinParameter::Speed.range().0, 0.0);
}

#[test]
fn defaults_outside_the_range_name_the_field() {
    let text = invalid_event_text(continuous(0.0, 1.0, 1.5).validate().unwrap_err());
    assert!(text.contains("kind.default"), "{text}");

    let text = invalid_event_text(continuous(1.0, 0.0, 0.5).validate().unwrap_err());
    assert!(text.contains("kind.max"), "{text}");

    let discrete = AudioEventParameterInfo {
        name: "Gear".to_string(),
        kind: ParameterKind::Discrete {
            min: 1,
            max: 6,
            default: 0,
        },
        flags: AudioEventParameterFlags::empty(),
    };
    let text = invalid_event_text(discrete.validate().unwrap_err());
    assert!(text.contains("kind.default"), "{text}");
}

#[test]
fn labeled_default_must_index_a_label() {
    let labeled = AudioEventParameterInfo {
        name: "Surface".to_string(),
        kind: ParameterKind::Labeled {
            labels: vec!["Concrete".to_string(), "Wood".to_string()],
            default: 2,
        },
        flags: AudioEventParameterFlags::empty(),
    };
    let text = invalid_event_text(labeled.validate().unwrap_err());
    assert!(text.contains("kind.default"), "{text}");

    let labeled = AudioEventParameterInfo {
        name: "Surface".to_string(),
        kind: ParameterKind::Labeled {
            labels: vec![],
            default: 0,
        },
        flags: AudioEventParameterFlags::empty(),
    };
    let text = invalid_event_text(labeled.validate().unwrap_err());
    assert!(text.contains("kind.labels"), "{text}");
}

#[test]
fn flags_round_trip_as_flag_names() {
    let mut parameter = continuous(0.0, 1.0, 0.5);
    parameter.flags = AudioEventParameterFlags::GLOBAL | AudioEventParameterFlags::HOLD_ON_STOP;
    let value = to_value(&parameter).expect("parameter serializes");
    assert_eq!(value["flags"], Value::from("GLOBAL | HOLD_ON_STOP"));
    assert_eq!(value["kind"]["type"], Value::from("continuous"));
    let round_tripped: AudioEventParameterInfo = acacia_binary::from_value(value).expect("value decodes");
    assert_eq!(round_tripped, parameter);
}

#[test]
fn flags_default_to_empty_when_absent() {
    let mut value = to_value(continuous(0.0, 1.0, 0.5)).expect("parameter serializes");
    value.as_table_mut().expect("parameter is a table").remove("flags");
    let parameter: AudioEventParameterInfo = acacia_binary::from_value(value).expect("value decodes");
    assert_eq!(parameter.flags, AudioEventParameterFlags::empty());
}

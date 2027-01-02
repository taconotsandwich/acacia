use super::*;
use crate::timeline::{Marker, Region};
use crate::{Instrument, StealingMode};

fn definition(instrument: Instrument, transition: EventTransition) -> AudioEventDefinition {
    AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "test".into(),
        bus: "Master".into(),
        priority: acacia_audio_core::AudioPriority::new(128),
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument,
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline {
            markers: vec![Marker {
                name: "Hit".into(),
                position_seconds: 0.5,
            }],
            regions: vec![Region {
                name: "Body".into(),
                start: 0.25,
                end: 1.0,
            }],
            transitions: vec![transition],
            ..Timeline::default()
        },
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    }
}

fn single() -> Instrument {
    Instrument::Single {
        clip: "audio://loop".into(),
    }
}

fn jump(destination: TransitionDestination) -> EventTransition {
    EventTransition {
        name: "jump".into(),
        destination,
        instrument: None,
        bridge_seconds: None,
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization: Quantization::Immediate,
        fade: AudioFade::IMMEDIATE,
        late_policy: AudioTransitionLatePolicy::default(),
    }
}

fn to_marker() -> EventTransition {
    jump(TransitionDestination::Marker {
        name: "Hit".into(),
        offset_seconds: 0.0,
    })
}

fn invalid_event_text(error: AudioError) -> String {
    assert!(matches!(error, AudioError::InvalidEvent(_)), "{error:?}");
    error.to_string()
}

#[test]
fn transitions_need_an_instrument_with_a_clip_timeline() {
    definition(single(), to_marker())
        .validate()
        .expect("a single clip has a timeline to jump within");
    let scatterer = Instrument::Scatterer {
        clips: vec!["audio://drip".into()],
        interval_seconds: (0.5, 2.0),
        spread: 0.0,
        count: 1,
    };
    let text = invalid_event_text(definition(scatterer, to_marker()).validate().unwrap_err());
    assert!(text.contains("the instrument has no clip timeline"), "{text}");
}

#[test]
fn condition_bounds_must_be_finite_and_ordered() {
    let conditional = |min: f32, max: f32| EventTransition {
        conditions: vec![TransitionCondition {
            parameter: "Distance".into(),
            min,
            max,
        }],
        ..to_marker()
    };
    for (min, max) in [(0.0, 10.0), (5.0, 5.0)] {
        definition(single(), conditional(min, max))
            .validate()
            .unwrap_or_else(|error| panic!("{min}..={max}: {error}"));
    }
    for (min, max) in [(10.0, 0.0), (f32::NAN, 1.0), (0.0, f32::INFINITY)] {
        let text = invalid_event_text(definition(single(), conditional(min, max)).validate().unwrap_err());
        assert!(text.contains("needs finite, ordered condition bounds"), "{text}");
    }
}

#[test]
fn a_region_destination_starts_at_or_after_the_region_start() {
    let timeline = definition(single(), to_marker()).timeline;
    let region = |offset_seconds| TransitionDestination::Region {
        name: "Body".into(),
        offset_seconds,
    };
    assert_eq!(region(0.0).resolve(&timeline).unwrap(), 0.25);
    assert_eq!(region(0.5).resolve(&timeline).unwrap(), 0.75);
    for offset in [-0.125, 0.75] {
        assert!(region(offset).resolve(&timeline).is_err(), "offset {offset}");
    }
    definition(single(), jump(region(0.0)))
        .validate()
        .expect("the region start is a destination");
}

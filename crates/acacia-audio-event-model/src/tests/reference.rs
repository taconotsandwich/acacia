use super::*;
use crate::{StealingMode, Timeline};
use acacia_audio_clock::AudioFade;

fn definition(instrument: Instrument) -> AudioEventDefinition {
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
        timeline: Timeline::default(),
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    }
}

fn nested(event: &str, parameters: BTreeMap<String, f32>) -> Instrument {
    Instrument::Nested {
        event: event.into(),
        parameters,
        inherit_parameters: false,
        inherit_bus: false,
    }
}

fn overrides(count: usize) -> BTreeMap<String, f32> {
    (0..count).map(|index| (format!("p{index}"), 0.5)).collect()
}

fn start(parameters: BTreeMap<String, f32>) -> EventCommand {
    EventCommand::StartEvent {
        event: "child".into(),
        parameters,
    }
}

#[test]
fn a_start_sets_at_most_sixty_four_overrides() {
    for count in [0, 1, 64] {
        nested("child", overrides(count)).validate().expect("within the limit");
        start(overrides(count)).validate().expect("within the limit");
    }
    for error in [
        nested("child", overrides(65)).validate().unwrap_err(),
        start(overrides(65)).validate().unwrap_err(),
    ] {
        assert!(error.to_string().contains("at most 64 named finite values"), "{error}");
    }
}

/// An event `e<index>` of a chain of `length` events, each nesting the next;
/// the last plays a clip.
fn link(index: usize, length: usize) -> AudioEventDefinition {
    if index + 1 < length {
        definition(nested(&format!("e{}", index + 1), BTreeMap::new()))
    } else {
        definition(Instrument::Single { clip: "clip".into() })
    }
}

fn validate_chain(length: usize) -> Result<(), AudioError> {
    link(0, length).validate_nesting("e0", |reference| {
        let index = reference.strip_prefix('e')?.parse().ok()?;
        Some((reference.to_owned(), link(index, length)))
    })
}

#[test]
fn nesting_reaches_sixteen_levels_and_no_further() {
    for length in [1, 2, MAX_EVENT_NESTING] {
        validate_chain(length).unwrap_or_else(|error| panic!("{length} levels: {error}"));
    }
    for length in [MAX_EVENT_NESTING + 1, MAX_EVENT_NESTING + 2] {
        let error = validate_chain(length).unwrap_err().to_string();
        assert!(error.contains(REFUSED_NESTING), "{error}");
        assert!(
            error.contains(&format!("e0 nests {length} levels of events")),
            "{error}"
        );
    }
}

#[test]
fn a_cycle_is_refused_with_its_path() {
    let error = definition(nested("child", BTreeMap::new()))
        .validate_nesting("parent", |reference| {
            let back = match reference {
                "child" => "parent",
                "parent" => "child",
                _ => return None,
            };
            Some((reference.to_owned(), definition(nested(back, BTreeMap::new()))))
        })
        .unwrap_err()
        .to_string();
    assert!(error.contains(REFUSED_NESTING), "{error}");
    assert!(error.contains("parent starts child starts parent"), "{error}");
}

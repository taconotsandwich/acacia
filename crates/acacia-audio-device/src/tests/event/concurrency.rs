use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_event_model::{Instrument, StealingMode, Timeline};

fn definition(name: &str) -> AudioEventDefinition {
    AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: name.into(),
        bus: "Master".into(),
        priority: acacia_audio_core::AudioPriority::new(128),
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Programmer { name: "line".into() },
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    }
}

fn member(source: MemberSource) -> Member {
    Member {
        ducking: [None; 8],
        source,
        owner: None,
        order: 0,
        priority: 128,
        volume: 1.0,
        distance: 0.0,
        position: None,
        listeners: Default::default(),
        protected: false,
        monitor: None,
    }
}

#[test]
fn an_event_member_is_named_by_its_definition_and_a_voice_member_is_unnamed() {
    let event = member(MemberSource::Event(Arc::new(definition("footstep"))));
    assert_eq!(event.event_name(), Some("footstep"));

    let memory = acacia_audio_core::AudioMemory::default();
    let voice = member(MemberSource::voice(&AudioConcurrencyOptions::default(), &memory).unwrap());
    assert_eq!(voice.event_name(), None);
}

#[test]
fn a_voice_member_reserves_its_group_names_until_it_drops() {
    let memory = acacia_audio_core::AudioMemory::default();
    let dsp = Some(acacia_audio_core::AudioMemoryCategory::Dsp);
    let options = AudioConcurrencyOptions {
        groups: vec!["ab".into(), "cde".into()],
        ..Default::default()
    };

    let source = MemberSource::voice(&options, &memory).unwrap();

    assert_eq!(memory.usage(dsp).reserved_bytes, (2 * size_of::<String>() + 5) as u64);
    drop(source);
    assert_eq!(memory.usage(dsp).reserved_bytes, 0);
}

#[test]
fn a_retrigger_window_rounds_its_seconds_up_to_whole_frames() {
    let settings = |retrigger_seconds| AudioConcurrencySettings {
        retrigger_seconds,
        ..Default::default()
    };
    assert_eq!(retrigger_frames(settings(0.25), 48_000), 12_000);
    assert_eq!(retrigger_frames(settings(0.5), 3), 2);
    assert_eq!(retrigger_frames(settings(0.0), 48_000), 0);
}

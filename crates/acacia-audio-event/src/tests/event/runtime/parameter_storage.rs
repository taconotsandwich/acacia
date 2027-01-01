use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_event_model::EventTransition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;

#[test]
fn event_parameter_admission_rolls_back_before_ids_and_globals_are_published() {
    let mut h = Harness::new(32);
    let warmup = h
        .events
        .create(Arc::new(definition(Instrument::Programmer { name: "warmup".into() })))
        .unwrap();
    h.events.release(warmup).unwrap();
    let mut data = definition(Instrument::Single { clip: "tone".into() });
    for (name, flags) in [
        ("local", AudioEventParameterFlags::empty()),
        ("shared", AudioEventParameterFlags::GLOBAL),
    ] {
        data.parameters.push(AudioEventParameterInfo {
            name: name.into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 1.0,
                default: 0.5,
            },
            flags,
        });
    }
    data.timeline.markers.push(Marker {
        name: "cue".into(),
        position_seconds: 0.25,
    });
    data.timeline.transitions.push(EventTransition {
        name: "jump".into(),
        instrument: None,
        bridge_seconds: None,
        destination: TransitionDestination::Marker {
            name: "cue".into(),
            offset_seconds: 0.0,
        },
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization: Quantization::Immediate,
        fade: AudioFade::IMMEDIATE,
        late_policy: AudioTransitionLatePolicy::WaitForReady,
    });
    let data = Arc::new(data);
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let bytes = (2 * size_of::<acacia_audio_event_model::parameter_value::ParameterValue>() + 1) as u64;
    let next = h.events.next_id;
    for category in [Some(AudioMemoryCategory::Dsp), None] {
        let retained = memory.usage(category).reserved_bytes;
        memory.set_limit(category, retained + 1).unwrap();
        assert!(matches!(
            h.events.create(Arc::clone(&data)),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        assert_eq!(h.events.next_id, next);
        assert!(h.events.instances.is_empty());
        assert!(h.events.globals.is_empty());
        assert!(h.receiver.is_empty());
        memory.set_limit(category, u64::MAX).unwrap();
    }
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    let first = h.events.create(Arc::clone(&data)).unwrap();
    assert_eq!(first.raw(), next);
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained >= baseline + bytes);
    memory
        .set_limit(
            Some(AudioMemoryCategory::Dsp),
            memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        )
        .unwrap();
    assert!(matches!(
        h.events.create(Arc::clone(&data)),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(h.events.instances.len(), 1);
    h.events.set_parameter(first, "local", 0.75).unwrap();
    assert_eq!(h.events.instance(first).unwrap().local_parameter(0), 0.75);
    h.events.release(first).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained - bytes);
    let second = h.events.create(data).unwrap();
    assert_eq!(h.events.instance(second).unwrap().local_parameter(0), 0.5);
    h.events.release(second).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained - bytes);
}

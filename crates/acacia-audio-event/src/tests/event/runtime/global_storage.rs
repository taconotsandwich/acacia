use super::*;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;

#[test]
fn global_storage_refusal_is_atomic_and_reuses_retained_definitions() {
    let mut h = Harness::new(32);
    let warmup = h
        .events
        .create(Arc::new(definition(Instrument::Programmer { name: "warmup".into() })))
        .unwrap();
    h.events.release(warmup).unwrap();
    let mut data = definition(Instrument::Programmer { name: "input".into() });
    data.parameters = vec![
        AudioEventParameterInfo {
            name: "gain".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 1.0,
                default: 0.5,
            },
            flags: AudioEventParameterFlags::GLOBAL,
        },
        AudioEventParameterInfo {
            name: "mode".into(),
            kind: ParameterKind::Labeled {
                labels: vec!["a".repeat(4096), "b".repeat(4096)],
                default: 0,
            },
            flags: AudioEventParameterFlags::GLOBAL,
        },
    ];
    let data = Arc::new(data);
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let next = h.events.next_id;
    for category in [Some(AudioMemoryCategory::Dsp), None] {
        memory
            .set_limit(category, memory.usage(category).reserved_bytes + 2000)
            .unwrap();
        assert!(matches!(
            h.events.create(Arc::clone(&data)),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        assert!(h.events.globals.is_empty());
        assert!(h.events.instances.is_empty());
        assert_eq!(h.events.next_id, next);
        assert!(h.receiver.is_empty());
        memory.set_limit(category, u64::MAX).unwrap();
    }
    let first = h.events.create(Arc::clone(&data)).unwrap();
    assert_eq!(first.raw(), next);
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained >= baseline + 8192);
    h.events.set_global_parameter("gain", 0.75).unwrap();
    h.events.set_parameter_label(first, "mode", &"b".repeat(4096)).unwrap();
    h.events.release(first).unwrap();
    let instance_bytes = 2 * size_of::<acacia_audio_event_model::parameter_value::ParameterValue>() as u64;
    assert_eq!(memory.usage(None).reserved_bytes, retained - instance_bytes);
    memory
        .set_limit(
            Some(AudioMemoryCategory::Dsp),
            memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes + instance_bytes,
        )
        .unwrap();
    let second = h.events.create(data).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(h.events.parameter(second, "gain"), Some(0.75));
    assert_eq!(h.events.parameter(second, "mode"), Some(1.0));
    h.events.release(second).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained - instance_bytes);
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

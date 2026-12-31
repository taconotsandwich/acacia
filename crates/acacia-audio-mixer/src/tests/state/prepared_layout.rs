use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn shared_layout_admits_before_cloning_and_remains_charged_until_final_release() {
    for layout in [
        AudioSpeakerLayout::mono(),
        AudioSpeakerLayout::discrete(64).unwrap(),
        AudioSpeakerLayout::new(vec![
            AudioSpeaker::TopFrontRight,
            AudioSpeaker::FrontLeft,
            AudioSpeaker::LowFrequency,
        ])
        .unwrap(),
    ] {
        let config = AudioMixerSettings {
            mix_layout: Some(layout),
            ..Default::default()
        };
        let memory = AudioMemory::default();
        memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
        let mut result = None;
        let operations = measure_memory_operations(|| {
            result = Some(PreparedLayout::from_config(&config, &memory));
        });
        assert!(matches!(result.unwrap(), Err(AudioError::MemoryBudget { .. })));
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
        let prepared = PreparedLayout::from_config(&config, &memory).unwrap();
        assert_eq!(prepared.layout(), config.mix_layout.as_ref().unwrap());
        let retained = memory.usage(None).reserved_bytes;
        assert!(retained > 0);
        memory.set_limit(None, retained).unwrap();
        let observer = memory.clone();
        let cloned = Arc::clone(&prepared);
        drop(prepared);
        drop(memory);
        assert_eq!(observer.usage(None).reserved_bytes, retained);
        assert!(matches!(
            PreparedLayout::for_channels(2, &observer),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(cloned.channels(), config.mix_layout.as_ref().unwrap().channels());
        drop(cloned);
        assert_eq!(observer.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn generated_layout_admission_and_invalid_shapes_allocate_nothing_on_refusal() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    for channels in [1, 2, 64] {
        let mut result = None;
        let operations = measure_memory_operations(|| {
            result = Some(PreparedLayout::for_channels(channels, &memory));
        });
        assert!(matches!(result.unwrap(), Err(AudioError::MemoryBudget { .. })));
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    }
    for channels in [0, 65, u16::MAX] {
        let mut result = None;
        let operations = measure_memory_operations(|| {
            result = Some(PreparedLayout::for_channels(channels, &memory));
        });
        assert!(matches!(result.unwrap(), Err(AudioError::InvalidParameter { .. })));
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    }
    memory.set_limit(None, u64::MAX).unwrap();
    let prepared = PreparedLayout::from_config(&AudioMixerSettings::default(), &memory).unwrap();
    assert_eq!(prepared.layout(), &AudioSpeakerLayout::stereo());
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

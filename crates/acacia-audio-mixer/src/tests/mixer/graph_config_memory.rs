use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn retained_graph_config_refuses_before_cloning_and_releases_its_metadata() {
    let config = AudioConfig {
        output_device: Some("device:".repeat(1024)),
        mix_layout: Some(acacia_audio_core::SpeakerLayout::stereo()),
        ..Default::default()
    };
    let memory = AudioMemory::default();
    memory.set_limit(None, 4096).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedConfig::new(&config, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let mut prepared = PreparedConfig::new(&config, &memory).unwrap();
    assert_eq!(*prepared, config);
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > config.output_device.as_ref().unwrap().len() as u64);
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| {
        prepared.set_sample_rate(24_000);
        assert!(matches!(
            PreparedConfig::new(&prepared, &memory),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(prepared.sample_rate, 24_000);
    assert_eq!(config.sample_rate, 48_000);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "convolution")]
#[test]
fn graph_configuration_admits_impulse_identifiers_before_copying_effects() {
    let mut config = AudioConfig {
        buses: vec![],
        ..Default::default()
    };
    config
        .master
        .effects
        .push(DspEffectConfig::ConvolutionReverb {
            ir: "impulse:".repeat(1024),
            mix: 0.5,
            gain_db: 0.0,
        });
    let memory = AudioMemory::default();
    memory
        .set_limit(None, size_of::<DspEffectConfig>() as u64)
        .unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedConfig::new(&config, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let prepared = PreparedConfig::new(&config, &memory).unwrap();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        (size_of::<DspEffectConfig>() + 8192) as u64
    );
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

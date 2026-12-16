use super::*;
use acacia_audio_core::ChannelMixMatrixInternal;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn ambisonic_storage_is_admitted_before_allocation_and_released_with_the_decoder() {
    let memory = AudioMemory::default();
    let layout = AudioSpeakerLayout::surround_5_1();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedAmbisonic::new(Default::default(), &layout, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let prepared = PreparedAmbisonic::new(Default::default(), &layout, &memory).unwrap();
    let bytes = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    assert_eq!(
        bytes,
        (size_of::<PreparedAmbisonic>()
            + prepared.decoder.storage_bytes()
            + prepared.matrix.storage_bytes()
            + prepared.paths.identity.storage_bytes()) as u64
    );
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes - 1).unwrap();
    assert!(matches!(
        PreparedAmbisonic::new(Default::default(), &layout, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let prepared = PreparedAmbisonic::new(Default::default(), &layout, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn invalid_ambisonic_layout_releases_admission_without_retaining_partial_storage() {
    let memory = AudioMemory::default();
    let layout = AudioSpeakerLayout::discrete(4).unwrap();
    assert!(matches!(
        PreparedAmbisonic::new(Default::default(), &layout, &memory),
        Err(AudioError::InvalidParameter { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert!(memory.usage(None).peak_bytes > 0);
}

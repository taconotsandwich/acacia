use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

fn snapshot(effect: &ConvolutionReverb) -> Vec<u8> {
    let mut bytes = Vec::new();
    effect.write_snapshot(&mut bytes).unwrap();
    bytes
}

#[test]
fn convolution_plan_storage_covers_preparation_allocations_and_releases_with_the_effect() {
    for frames in [1, 32, 1024, 8192] {
        let memory = AudioMemory::default();
        let mut effect = None;
        let operations = measure_memory_operations(|| {
            effect = Some(ConvolutionReverb::new(frames, 2, &memory).unwrap());
        });
        let admitted = memory.usage(None).reserved_bytes;
        assert!(
            operations.allocated_bytes <= admitted,
            "{frames} frames: allocated {} bytes, admitted {admitted}",
            operations.allocated_bytes
        );
        drop(effect);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn convolution_storage_is_admitted_before_allocation_and_follows_the_processor() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            ConvolutionReverb::new(8, 2, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert!(matches!(
            ConvolutionReverb::new(usize::MAX, 2, &memory),
            Err(AudioError::InvalidParameter { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let mut effect = ConvolutionReverb::new(8, 2, &memory).unwrap();
    let bytes = |effect: &ConvolutionReverb| {
        ((effect.time.len() + effect.time_windows.len()) * size_of::<f32>()
            + (effect.scratch.len()
                + effect.spectrum.len()
                + effect.ir_partitions.len()
                + effect.input_fdl.len())
                * size_of::<Complex<f32>>()
            + acacia_audio_core::memory::fft::plan_storage_bytes(effect.fft_size, 2).unwrap())
            as u64
    };
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        bytes(&effect)
    );
    effect.set_impulse_response(&[0.25; 38], 2).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes(&effect));
    drop(effect);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn convolution_impulse_admission_preserves_history_when_overlap_is_refused() {
    let memory = AudioMemory::default();
    let mut effect = ConvolutionReverb::new(8, 2, &memory).unwrap();
    effect.set_impulse_response(&[0.25; 38], 2).unwrap();
    effect.process(&mut [0.5; 42], 21, 2, 48000, None);
    let before = snapshot(&effect);
    let retained = memory.usage(None).reserved_bytes;
    let replacement = [0.125; 80];
    let bins = effect.spectrum.len();
    let partitions = replacement.len().div_ceil(effect.partition_size);
    let ir_bytes = partitions * bins * size_of::<Complex<f32>>();
    let fdl_bytes = effect.channels * ir_bytes;
    for extra in [0, ir_bytes + fdl_bytes - 1] {
        memory.set_limit(None, retained + extra as u64).unwrap();
        assert!(matches!(
            effect.set_impulse_response(&replacement, 1),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        assert_eq!(snapshot(&effect), before);
    }
    memory
        .set_limit(None, retained + (ir_bytes + fdl_bytes) as u64)
        .unwrap();
    effect.set_impulse_response(&replacement, 1).unwrap();
    assert_eq!(effect.tail_samples(), replacement.len());
    assert!(effect.time_windows.iter().all(|value| *value == 0.0));
    assert!(
        effect
            .input_fdl
            .iter()
            .all(|value| *value == Complex::default())
    );
    assert!(memory.usage(None).reserved_bytes < retained + (ir_bytes + fdl_bytes) as u64);
    drop(effect);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn convolution_snapshot_restore_reuses_admitted_history_without_allocating() {
    let memory = AudioMemory::default();
    let mut original = ConvolutionReverb::new(8, 2, &memory).unwrap();
    original.set_impulse_response(&[0.25; 38], 2).unwrap();
    original.process(&mut [0.5; 42], 21, 2, 48000, None);
    let saved = snapshot(&original);
    let mut restored = ConvolutionReverb::new(8, 2, &memory).unwrap();
    restored.set_impulse_response(&[0.0; 38], 2).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| restored.restore_snapshot(&saved).unwrap());
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(snapshot(&restored), saved);
    let operations = measure_memory_operations(|| {
        assert!(
            restored
                .restore_snapshot(&saved[..saved.len() - 1])
                .is_err()
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(snapshot(&restored), saved);
    let mut expected = [0.0; 70];
    let mut actual = expected;
    original.process(&mut expected, 35, 2, 48000, None);
    restored.process(&mut actual, 35, 2, 48000, None);
    assert_eq!(actual, expected);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
}

use crate::dsp::{Chorus, DspEffect, DspEffectKind, Flanger, Limiter, Reverb};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use acacia_audio_core::{AudioError, AudioMemory};

const KINDS: [DspEffectKind; 4] = [
    DspEffectKind::Reverb,
    DspEffectKind::Limiter,
    DspEffectKind::Chorus,
    DspEffectKind::Flanger,
];

fn processor(kind: DspEffectKind, memory: &AudioMemory) -> Result<Box<dyn DspEffect>, AudioError> {
    Ok(match kind {
        DspEffectKind::Reverb => Box::new(Reverb::new(2, 48000, memory)?),
        DspEffectKind::Limiter => Box::new(Limiter::new(2, 48000, memory)?),
        DspEffectKind::Chorus => Box::new(Chorus::new(2, 48000, memory)?),
        DspEffectKind::Flanger => Box::new(Flanger::new(2, 48000, memory)?),
        _ => unreachable!(),
    })
}

#[test]
fn effect_histories_refuse_before_allocation_and_release_partial_construction() {
    for kind in KINDS {
        let memory = AudioMemory::default();
        memory.set_limit(None, 0).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                processor(kind, &memory),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(
            (operations.allocations, operations.deallocations),
            (0, 0),
            "{kind:?}"
        );
        memory.set_limit(None, u64::MAX).unwrap();
        let effect = processor(kind, &memory).unwrap();
        let retained = memory.usage(None).reserved_bytes;
        assert!(retained > 0);
        drop(effect);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(None, retained - 1).unwrap();
        assert!(matches!(
            processor(kind, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, 0, "{kind:?}");
        memory.set_limit(None, retained).unwrap();
        let effect = processor(kind, &memory).unwrap();
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        drop(effect);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn effect_history_restore_reuses_storage_and_validates_before_mutating() {
    for kind in KINDS {
        let memory = AudioMemory::default();
        let mut original = processor(kind, &memory).unwrap();
        original.process(&mut [0.25; 1024], 512, 2, 48000, None);
        let mut snapshot = Vec::new();
        original.write_snapshot(&mut snapshot).unwrap();
        let mut restored = processor(kind, &memory).unwrap();
        let retained = memory.usage(None).reserved_bytes;
        memory.set_limit(None, retained).unwrap();
        let operations =
            measure_memory_operations(|| restored.restore_snapshot(&snapshot).unwrap());
        assert_eq!(
            (operations.allocations, operations.deallocations),
            (0, 0),
            "{kind:?}"
        );
        let mut actual = Vec::new();
        restored.write_snapshot(&mut actual).unwrap();
        assert_eq!(actual, snapshot, "{kind:?}");
        let truncated = &snapshot[..snapshot.len() - 1];
        let operations =
            measure_memory_operations(|| assert!(restored.restore_snapshot(truncated).is_err()));
        assert_eq!(
            (operations.allocations, operations.deallocations),
            (0, 0),
            "{kind:?}"
        );
        actual.clear();
        restored.write_snapshot(&mut actual).unwrap();
        assert_eq!(actual, snapshot, "{kind:?}");
        assert_eq!(memory.usage(None).reserved_bytes, retained);
    }
}

use super::*;
use acacia_audio_effects::CurveShape;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn recorded_mix() -> RecordedSnapshotMix {
    RecordedSnapshotMix {
        enabled: true,
        layers: vec![RecordedSnapshotLayer {
            volume_db: -12.0,
            ramps: vec![RecordedSnapshotRamp {
                from_weight: 0.0,
                to_weight: 1.0,
                start_at: RecordedScheduledTime::DspSample { sample: 0 },
                duration_samples: 100,
                shape: CurveShape::Linear,
            }],
        }],
    }
}

#[test]
fn replay_snapshot_layers_use_the_replay_budget_and_preserve_fades() {
    let memory = acacia_audio_core::AudioMemory::default();
    let clock = std::sync::Arc::new(acacia_audio_clock::DspClock::new(1_000));
    let mut schedule = ReplaySchedule::new(clock, &acacia_audio_core::AudioMemory::default());
    for category in [None, Some(acacia_audio_core::AudioMemoryCategory::Dsp)] {
        memory.set_limit(category, 0).unwrap();
        let recorded = recorded_mix();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                recorded.prepare(&mut schedule, &memory),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(category, u64::MAX).unwrap();
    }
    let recorded = recorded_mix();
    let mut restored = None;
    let operations = measure_memory_operations(|| {
        restored = Some(recorded.prepare(&mut schedule, &memory).unwrap());
    });
    let restored = restored.unwrap();
    let reserved = memory.usage(None).reserved_bytes;
    assert_eq!(reserved, operations.allocated_bytes);
    for (sample, db) in [(0, 0.0), (50, -6.0), (100, -12.0)] {
        assert_eq!(restored.gain_at(sample), acacia_audio_mixer::config::db_to_linear(db));
    }
    let mut disabled = recorded_mix();
    disabled.enabled = false;
    let disabled = disabled.prepare(&mut schedule, &memory).unwrap();
    assert_eq!(disabled.gain_at(100), 1.0);
    drop(disabled);
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    drop(restored);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

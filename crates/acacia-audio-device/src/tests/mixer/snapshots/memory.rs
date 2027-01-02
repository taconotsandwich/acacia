#[cfg(test)]
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioError, AudioMemory};
#[cfg(test)]
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::mixer::snapshots::SnapshotActivation;
use acacia_audio_mixer::mixer::snapshots::Snapshots;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::sync::Arc;

fn snapshot(name: &str) -> AudioSnapshot {
    AudioSnapshot::new(name)
        .with_priority(1)
        .with_bus_volumes(vec![("Master".into(), -12.0), ("Music/Vocals".into(), -6.0)])
        .with_effect_params(vec![("Music/Reverb".into(), 1, 0, 0.5)])
        .with_fade_in_seconds(0.0)
        .with_fade_out_seconds(0.1)
}

#[test]
fn snapshot_registry_accounts_for_nested_definitions_and_growth() {
    let memory = AudioMemory::default();
    let mut snapshots = Snapshots::new(memory.clone());
    for name in ["Room", "Underwater", "Quiet", "Concert", "Muted"] {
        let mut data = snapshot(name);
        let before = memory.usage(None).reserved_bytes;
        let operations = measure_memory_operations(|| snapshots.register(&data).unwrap());
        assert_eq!(
            memory.usage(None).reserved_bytes - before,
            operations.allocated_bytes - operations.deallocated_bytes
        );
        data.bus_volumes[0].1 = 12.0;
        data.effect_params[0].0.clear();
        let retained = snapshots.definition(name).unwrap();
        assert_eq!(retained.bus_volumes[0].1, -12.0);
        assert_eq!(retained.effect_params[0].0, "Music/Reverb");
    }
    let before = memory.usage(None).reserved_bytes;
    let operations = measure_memory_operations(|| drop(snapshots));
    assert_eq!(operations.deallocated_bytes, before);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn snapshot_definition_admission_rejects_copies_and_rolls_back_partial_registration() {
    let memory = AudioMemory::default();
    let data = snapshot("Room");
    let mut replacement = data.clone();
    replacement.bus_volumes[0].1 = -24.0;
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let mut snapshots = Snapshots::new(memory.clone());
        memory.set_limit(category, 0).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                snapshots.register(&data),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations, MemoryOperations::default());
        memory.set_limit(category, u64::MAX).unwrap();
        snapshots.register(&data).unwrap();
        let needed = memory.usage(None).reserved_bytes;
        drop(snapshots);
        let mut snapshots = Snapshots::new(memory.clone());
        memory.set_limit(category, needed - 1).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                snapshots.register(&data),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert!(operations.allocations > 0);
        assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        assert!(snapshots.definition("Room").is_none());
        memory.set_limit(category, needed).unwrap();
        snapshots.register(&data).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                snapshots.register(&replacement),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations, MemoryOperations::default());
        assert_eq!(snapshots.definition("Room"), Some(&data));
        assert_eq!(memory.usage(None).reserved_bytes, needed);
        drop(snapshots);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(category, u64::MAX).unwrap();
    }
}

#[test]
fn snapshot_active_definition_survives_registration_replacement_and_owner_fades() {
    let memory = AudioMemory::default();
    let mut snapshots = Snapshots::new(memory.clone());
    let data = Arc::new(snapshot("Room"));
    snapshots.register(&data).unwrap();
    let registry_bytes = memory.usage(None).reserved_bytes;
    snapshots.activate("Room", 0, 1_000, AudioFade::IMMEDIATE).unwrap();
    snapshots
        .acquire(
            data.clone(),
            AudioEventId::from_raw(9),
            0.into(),
            1_000,
            0.5,
            AudioFade::IMMEDIATE,
        )
        .unwrap();
    assert!(Arc::ptr_eq(&snapshots.active[0].data, &snapshots.definitions[0]));
    let old_definition = Arc::as_ptr(&snapshots.active[0].data);
    let mut replacement = (*data).clone();
    replacement.bus_volumes[0].1 = -24.0;
    snapshots.register(&replacement).unwrap();
    assert_ne!(old_definition, Arc::as_ptr(&snapshots.definitions[0]));
    assert_eq!(old_definition, Arc::as_ptr(&snapshots.active[0].data));
    assert_eq!(snapshots.definition("Room").unwrap().bus_volumes[0].1, -24.0);
    assert_eq!(snapshots.active[0].data.bus_volumes[0].1, -12.0);
    assert!(snapshots.activate("Room", 0, 1_000, AudioFade::IMMEDIATE).is_err());
    assert_eq!(
        snapshots
            .release("Room", AudioEventId::from_raw(9), 0, 1_000, AudioFade::linear(0.1))
            .unwrap(),
        100
    );
    snapshots.deactivate("Room", 0, 1_000, AudioFade::linear(0.1)).unwrap();
    let held = memory.usage(None).reserved_bytes;
    snapshots.retire_finished(99);
    assert_eq!(memory.usage(None).reserved_bytes, held);
    assert!(snapshots.is_active("Room", 99));
    let operations = measure_memory_operations(|| snapshots.retire_finished(100));
    assert_eq!(held - memory.usage(None).reserved_bytes, operations.deallocated_bytes);
    assert_eq!(memory.usage(None).reserved_bytes, registry_bytes);
    assert!(!snapshots.is_active("Room", 100));
    snapshots.activate("Room", 100, 1_000, AudioFade::IMMEDIATE).unwrap();
    assert_eq!(snapshots.active[0].data.bus_volumes[0].1, -24.0);
    drop(snapshots);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn snapshot_owner_growth_refusal_preserves_claims_and_activation_order() {
    let memory = AudioMemory::default();
    let mut snapshots = Snapshots::new(memory.clone());
    let data = Arc::new(snapshot("Room"));
    snapshots.register(&data).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    for id in [9, 1] {
        snapshots
            .acquire(
                data.clone(),
                AudioEventId::from_raw(id),
                0.into(),
                1_000,
                0.5,
                AudioFade::IMMEDIATE,
            )
            .unwrap();
    }
    assert_eq!(
        snapshots.active[0]
            .owners
            .iter()
            .map(|(id, _)| id.raw())
            .collect::<Vec<_>>(),
        [1, 9]
    );
    let retained = memory.usage(None).reserved_bytes;
    let order = snapshots.next_order;
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        memory.set_limit(category, retained).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                snapshots.acquire(
                    data.clone(),
                    AudioEventId::from_raw(5),
                    0.into(),
                    1_000,
                    1.0,
                    AudioFade::IMMEDIATE
                ),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations, MemoryOperations::default());
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        assert_eq!(snapshots.next_order, order);
        assert_eq!(snapshots.active[0].owners.len(), 2);
        assert_eq!(snapshots.active[0].weight(0), 0.5);
        memory.set_limit(category, u64::MAX).unwrap();
    }
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| {
        snapshots
            .acquire(
                data.clone(),
                AudioEventId::from_raw(1),
                0.into(),
                1_000,
                0.75,
                AudioFade::IMMEDIATE,
            )
            .unwrap();
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(snapshots.active[0].weight(0), 0.75);
    memory.set_limit(None, u64::MAX).unwrap();
    let operations = measure_memory_operations(|| {
        snapshots
            .acquire(
                data.clone(),
                AudioEventId::from_raw(5),
                0.into(),
                1_000,
                1.0,
                AudioFade::IMMEDIATE,
            )
            .unwrap();
    });
    assert_eq!(
        memory.usage(None).reserved_bytes - retained,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    assert_eq!(
        snapshots.active[0]
            .owners
            .iter()
            .map(|(id, _)| id.raw())
            .collect::<Vec<_>>(),
        [1, 5, 9]
    );
    for id in [1, 5, 9] {
        snapshots
            .release("Room", AudioEventId::from_raw(id), 0, 1_000, AudioFade::IMMEDIATE)
            .unwrap();
    }
    snapshots.retire_finished(0);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn snapshot_new_activation_rolls_back_prepared_storage_when_owner_admission_fails() {
    let memory = AudioMemory::default();
    let mut snapshots = Snapshots::new(memory.clone());
    let data = Arc::new(snapshot("Room"));
    snapshots.register(&data).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let active_storage = 2 * size_of::<SnapshotActivation>() as u64;
    memory.set_limit(None, baseline + active_storage).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            snapshots.acquire(
                data.clone(),
                AudioEventId::from_raw(1),
                0.into(),
                1_000,
                0.5,
                AudioFade::IMMEDIATE
            ),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations.allocated_bytes, active_storage);
    assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(snapshots.next_order, 0);
    assert!(snapshots.active.is_empty());
    memory.set_limit(None, u64::MAX).unwrap();
    snapshots
        .acquire(
            data,
            AudioEventId::from_raw(1),
            0.into(),
            1_000,
            0.5,
            AudioFade::IMMEDIATE,
        )
        .unwrap();
    assert_eq!(snapshots.active[0].weight(0), 0.5);
    drop(snapshots);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn snapshot_event_definition_is_admitted_and_shared_until_its_last_owner_retires() {
    let memory = AudioMemory::default();
    let mut snapshots = Snapshots::new(memory.clone());
    let data = Arc::new(snapshot("Event-only"));
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            snapshots.acquire(
                data.clone(),
                AudioEventId::from_raw(1),
                0.into(),
                1_000,
                0.5,
                AudioFade::IMMEDIATE
            ),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations, MemoryOperations::default());
    assert!(snapshots.active.is_empty());
    memory.set_limit(None, u64::MAX).unwrap();
    let operations = measure_memory_operations(|| {
        snapshots
            .acquire(
                data.clone(),
                AudioEventId::from_raw(1),
                0.into(),
                1_000,
                0.5,
                AudioFade::IMMEDIATE,
            )
            .unwrap();
    });
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(retained, operations.allocated_bytes);
    assert_eq!(operations.deallocations, 0);
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| {
        snapshots
            .acquire(
                data.clone(),
                AudioEventId::from_raw(2),
                0.into(),
                1_000,
                1.0,
                AudioFade::IMMEDIATE,
            )
            .unwrap();
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(Arc::strong_count(&data), 1, "engine keeps its own admitted metadata");
    drop(data);
    snapshots
        .release("Event-only", AudioEventId::from_raw(1), 0, 1_000, AudioFade::IMMEDIATE)
        .unwrap();
    snapshots.retire_finished(0);
    assert!(snapshots.is_active("Event-only", 0));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    snapshots
        .release("Event-only", AudioEventId::from_raw(2), 0, 1_000, AudioFade::IMMEDIATE)
        .unwrap();
    snapshots.retire_finished(0);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn mixer_snapshot_registration_reports_budget_failure_without_replacing_the_definition() {
    let config = acacia_audio_mixer::config::AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let audio = crate::AudioState::new(sender, &config);
    let mut mixer = crate::AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let memory = audio.memory();
    let mut data = snapshot("Room");
    data.bus_volumes.truncate(1);
    data.effect_params.clear();
    mixer.register_snapshot(&data).unwrap();
    mixer.activate_snapshot("Room", AudioFade::IMMEDIATE).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let mut replacement = data.clone();
    replacement.bus_volumes[0].1 = -24.0;
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            mixer.register_snapshot(&replacement),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(mixer.snapshot("Room"), Some(&data));
    assert!(mixer.snapshot_active("Room"));
    assert!(receiver.is_empty());
    memory.set_limit(None, u64::MAX).unwrap();
    mixer.update_snapshots().unwrap();
    let acacia_audio_mixer::command::AudioCommand::SetBusSnapshot { mix, .. } = receiver.try_recv().unwrap() else {
        panic!("snapshot command");
    };
    assert_eq!(mix.gain_at(0), acacia_audio_mixer::config::db_to_linear(-12.0));
}

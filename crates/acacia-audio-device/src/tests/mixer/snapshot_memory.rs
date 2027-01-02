use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_mixer::mixer::snapshot_ramp::SnapshotLayer;
use acacia_audio_mixer::mixer::snapshot_ramp::SnapshotMix;
use acacia_audio_mixer::mixer::snapshot_ramp::SnapshotRamp;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn mix(memory: &AudioMemory) -> Result<SnapshotMix, AudioError> {
    SnapshotMix::new(
        std::iter::once_with(|| {
            SnapshotLayer::new(
                -12.0,
                [Ok(SnapshotRamp {
                    from_weight: 0.0,
                    to_weight: 1.0,
                    start_at: 0.into(),
                    duration_samples: 100,
                    shape: acacia_audio_effects::CurveShape::Linear,
                })]
                .into_iter(),
                memory,
            )
        }),
        memory,
    )
}

#[test]
fn snapshot_layers_admit_exact_storage_and_clones_keep_one_owner() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(mix(&memory), Err(AudioError::MemoryBudget { .. })));
    });
    assert_eq!(operations, MemoryOperations::default());
    memory.set_limit(None, u64::MAX).unwrap();
    let mut original = None;
    let operations = measure_memory_operations(|| original = Some(mix(&memory).unwrap()));
    let reserved = memory.usage(None).reserved_bytes;
    assert_eq!(reserved, operations.allocated_bytes);
    assert_eq!(operations.deallocations, 0);
    let original = original.unwrap();
    let mut cloned = None;
    let operations = measure_memory_operations(|| cloned = Some(original.clone()));
    assert_eq!(operations, MemoryOperations::default());
    let mut cloned = cloned.unwrap();
    drop(original);
    let operations = measure_memory_operations(|| cloned.disable());
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(cloned.gain_at(100), 1.0);
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    drop(cloned);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    for allowance in [reserved / 2, reserved - 1] {
        memory.set_limit(None, allowance).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(mix(&memory), Err(AudioError::MemoryBudget { .. })));
        });
        assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn snapshot_budget_failure_preserves_live_mix_and_retirement_reclaims_off_thread() {
    let config = acacia_audio_mixer::config::AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let audio = crate::AudioState::new(sender, &config);
    let mut mixer = crate::AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut engine = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    let memory = audio.memory();
    mixer
        .register_snapshot(
            &acacia_audio_mixer::event::snapshot::AudioSnapshot::new("Room")
                .with_priority(1)
                .with_bus_volumes(vec![("Master".into(), -12.0)])
                .with_effect_params(vec![])
                .with_fade_in_seconds(0.0)
                .with_fade_out_seconds(0.0),
        )
        .unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    mixer
        .activate_snapshot("Room", acacia_audio_clock::AudioFade::IMMEDIATE)
        .unwrap();
    let activation_bytes = memory.usage(None).reserved_bytes - baseline;
    mixer.update_snapshots().unwrap();
    let command = receiver.try_recv().unwrap();
    let operations = measure_memory_operations(|| engine.apply_command(command).unwrap());
    assert_eq!(operations, MemoryOperations::default());
    engine.drain_reclaims();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > baseline);
    let expected = engine.graph.buses[0].snapshot.gain_at(0);
    assert!((expected - acacia_audio_mixer::config::db_to_linear(-12.0)).abs() < 1e-6);
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(mixer.update_snapshots(), Err(AudioError::MemoryBudget { .. })));
    });
    assert_eq!(operations.allocations, 0);
    assert!(receiver.is_empty());
    assert_eq!(engine.graph.buses[0].snapshot.gain_at(0), expected);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    mixer
        .deactivate_snapshot("Room", acacia_audio_clock::AudioFade::IMMEDIATE)
        .unwrap();
    mixer.update_snapshots().unwrap();
    let command = receiver.try_recv().unwrap();
    let operations = measure_memory_operations(|| engine.apply_command(command).unwrap());
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(memory.usage(None).reserved_bytes, retained - activation_bytes);
    assert_eq!(engine.graph.buses[0].snapshot.gain_at(0), 1.0);
    engine.drain_reclaims();
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn shared_snapshot_serialization_preserves_layers_and_disabled_state_without_allocating() {
    let memory = AudioMemory::default();
    let mut mix = mix(&memory).unwrap();
    mix.disable();
    let mut bytes = Vec::with_capacity(2048);
    let operations = measure_memory_operations(|| serde_json::to_writer(&mut bytes, &mix).unwrap());
    assert_eq!(operations, MemoryOperations::default());
    let recorded: acacia_audio_capture::RecordedSnapshotMix = serde_json::from_slice(&bytes).unwrap();
    assert!(!recorded.enabled);
    assert_eq!(recorded.layers.len(), 1);
    assert_eq!(recorded.layers[0].volume_db, -12.0);
    assert_eq!(recorded.layers[0].ramps[0].to_weight, 1.0);
}

#[test]
fn snapshot_scalar_updates_preserve_priority_and_latest_base_without_allocating() {
    let config = acacia_audio_mixer::config::AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let audio = crate::AudioState::new(sender, &config);
    let mut mixer = crate::AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let handle = mixer
        .add_effect(
            acacia_audio_core::AudioBusId::MASTER,
            &acacia_audio_effects::effects::AudioEffectConfig::Gain { gain_db: 0.0 },
        )
        .unwrap();
    for (name, priority, values) in [("Low", 1, &[-6.0, -9.0][..]), ("High", 2, &[-12.0][..])] {
        mixer
            .register_snapshot(
                &acacia_audio_mixer::event::snapshot::AudioSnapshot::new(name)
                    .with_priority(priority)
                    .with_bus_volumes(vec![])
                    .with_effect_params(values.iter().map(|value| ("Master".into(), 0, 0, *value)).collect())
                    .with_fade_in_seconds(0.0)
                    .with_fade_out_seconds(0.0),
            )
            .unwrap();
        mixer
            .activate_snapshot(name, acacia_audio_clock::AudioFade::IMMEDIATE)
            .unwrap();
    }
    mixer.update_snapshots().unwrap();
    while let Ok(command) = receiver.try_recv() {
        drop(command);
    }
    let memory = audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    for (release, base, expected) in [
        (None, -3.0, -12.0),
        (Some("High"), -2.0, -9.0),
        (Some("Low"), -1.0, -1.0),
    ] {
        if let Some(name) = release {
            mixer
                .deactivate_snapshot(name, acacia_audio_clock::AudioFade::IMMEDIATE)
                .unwrap();
        }
        let operations = measure_memory_operations(|| mixer.set_effect_param(handle, 0, base).unwrap());
        assert_eq!(operations, MemoryOperations::default());
        let acacia_audio_mixer::command::AudioCommand::SetBusEffectParam { value, .. } = receiver.try_recv().unwrap()
        else {
            panic!("effect parameter update")
        };
        assert_eq!(value.float(), Some(expected));
        assert_eq!(mixer.effect(handle).unwrap().values[0].float(), Some(base));
        assert_eq!(memory.usage(None).reserved_bytes, retained);
    }
}

#[test]
fn snapshot_effect_queue_failure_keeps_the_pending_override_for_retry() {
    let config = acacia_audio_mixer::config::AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let audio = crate::AudioState::new(sender, &config);
    let mut mixer = crate::AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut engine = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    let handle = mixer
        .add_effect(
            acacia_audio_core::AudioBusId::MASTER,
            &acacia_audio_effects::effects::AudioEffectConfig::Gain { gain_db: 0.0 },
        )
        .unwrap();
    mixer
        .register_snapshot(
            &acacia_audio_mixer::event::snapshot::AudioSnapshot::new("Room")
                .with_priority(1)
                .with_bus_volumes(vec![])
                .with_effect_params(vec![("Master".into(), 0, 0, -12.0)])
                .with_fade_in_seconds(0.0)
                .with_fade_out_seconds(0.0),
        )
        .unwrap();
    mixer
        .activate_snapshot("Room", acacia_audio_clock::AudioFade::IMMEDIATE)
        .unwrap();
    assert!(matches!(mixer.update_snapshots(), Err(AudioError::CommandQueueFull)));
    engine.apply_command(receiver.try_recv().unwrap()).unwrap();
    mixer.update_snapshots().unwrap();
    assert!(matches!(
        mixer.set_effect_param(handle, 0, -3.0),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(mixer.effect(handle).unwrap().values[0].float(), Some(0.0));
    engine.apply_command(receiver.try_recv().unwrap()).unwrap();
    let value = engine.graph.buses[0].effects.slots[0]
        .as_ref()
        .unwrap()
        .effect()
        .param(0)
        .and_then(|value| acacia_audio_effects::engine::float_value(&value));
    assert_eq!(value, Some(-12.0));
    mixer
        .deactivate_snapshot("Room", acacia_audio_clock::AudioFade::IMMEDIATE)
        .unwrap();
    mixer.update_snapshots().unwrap();
    engine.apply_command(receiver.try_recv().unwrap()).unwrap();
    let value = engine.graph.buses[0].effects.slots[0]
        .as_ref()
        .unwrap()
        .effect()
        .param(0)
        .and_then(|value| acacia_audio_effects::engine::float_value(&value));
    assert_eq!(value, Some(0.0));
}

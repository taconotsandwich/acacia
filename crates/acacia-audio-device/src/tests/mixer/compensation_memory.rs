use crate::{AudioMixer, AudioState};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::arc_storage_bytes;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::compensation::CompensationMeter;
use acacia_audio_mixer::{mixer::compensation::CompensationPreparation, mixer::compensation::LatencyCompensation};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::Arc;

fn preparation() -> CompensationPreparation {
    CompensationPreparation {
        frames: 16,
        channels: 2,
        max_frames: 64,
        spatial_rendered: true,
        sample_rate: 48000,
        voices: 2,
        buses: 1,
        send_slots: 32,
    }
}

fn bytes(preparation: CompensationPreparation) -> u64 {
    preparation.storage_bytes()
}

#[test]
fn compensation_admits_all_storage_before_allocating_and_keeps_shared_meter_charged() {
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let memory = AudioMemory::default();
        let preparation = preparation();
        let expected = bytes(preparation);
        memory.set_limit(category, expected - 1).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                preparation.build(&memory),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        assert_eq!(memory.usage(None).peak_bytes, 0);
        memory.set_limit(category, expected).unwrap();
        let compensation = preparation.build(&memory).unwrap();
        assert_eq!(memory.usage(None).reserved_bytes, expected);
        let meter = Arc::clone(&compensation.meter);
        drop(compensation);
        assert_eq!(
            memory.usage(None).reserved_bytes,
            arc_storage_bytes::<CompensationMeter>() as u64
        );
        drop(meter);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn compensation_checkpoint_validates_without_temporary_allocations_and_admits_restore() {
    let source_memory = AudioMemory::default();
    let source = preparation().build(&source_memory).unwrap();
    let mut snapshot = Vec::new();
    source.write_snapshot(&mut snapshot).unwrap();
    let memory = AudioMemory::default();
    memory.set_limit(None, bytes(preparation()) - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            LatencyCompensation::from_snapshot(&snapshot, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes(preparation())).unwrap();
    let restored = LatencyCompensation::from_snapshot(&snapshot, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes(preparation()));
    assert_eq!(restored.memory, source.memory);
    drop(restored);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    for length in 0..snapshot.len() {
        let operations = measure_memory_operations(|| {
            assert!(LatencyCompensation::from_snapshot(&snapshot[..length], &memory).is_err());
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    }
}

#[test]
fn compensation_rejected_control_replacement_keeps_the_previous_meter_and_budget() {
    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    mixer.set_latency_compensation(8).unwrap();
    let accepted = memory.usage(None).reserved_bytes;
    assert!(accepted > baseline);
    let status = mixer.latency_compensation();
    assert!(matches!(
        mixer.set_latency_compensation(16),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, accepted);
    assert_eq!(mixer.latency_compensation(), status);
    memory.set_limit(None, accepted).unwrap();
    assert!(matches!(
        mixer.set_latency_compensation(16),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, accepted);
    assert_eq!(mixer.latency_compensation(), status);
    let command = receiver.recv().unwrap();
    drop(command);
    assert_eq!(
        memory.usage(None).reserved_bytes,
        baseline + arc_storage_bytes::<CompensationMeter>() as u64
    );
    mixer.set_latency_compensation(0).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

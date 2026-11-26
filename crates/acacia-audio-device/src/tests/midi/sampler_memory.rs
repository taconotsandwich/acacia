use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::arc_storage_bytes;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_midi::MidiQueueOptions;
use acacia_audio_midi::bank::MidiArticulation;
use acacia_audio_midi::sampler::SamplerInternal;
use acacia_audio_midi::sampler::recording::{BorrowedMidiSampler, RecordedMidiSampler};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::Arc;

fn options(voices: u16, capacity: u32, max_message_bytes: u32) -> MidiSamplerOptions {
    MidiSamplerOptions {
        max_voices: voices,
        max_message_bytes,
        queue: MidiQueueOptions {
            capacity,
            max_bytes: max_message_bytes,
        },
        ..Default::default()
    }
}

#[test]
fn sampler_runtime_budget_covers_slots_kernels_decoder_and_shared_monitor() {
    let bank = bank(vec![region()], MidiArticulation::default());
    for options in [
        options(1, 1, 3),
        options(8, 128, 1024),
        options(256, 64, 1_048_576),
    ] {
        let memory = AudioMemory::default();
        let shared_bank = memory.resample_bank().unwrap();
        let baseline = memory.usage(None).reserved_bytes;
        let mut sampler = None;
        let operations = measure_memory_operations(|| {
            sampler = Some(Sampler::new(&memory, bank.clone(), None, 100, options).unwrap());
        });
        let usage = memory.usage(None);
        let retained = operations.allocated_bytes - operations.deallocated_bytes;
        assert!(
            usage.reserved_bytes - baseline >= retained,
            "runtime retained {retained}, operations {operations:?}, baseline {baseline}, usage {usage:?}"
        );
        assert!(usage.peak_bytes - baseline >= operations.peak_live_bytes);
        let mut sampler = sampler.unwrap();
        let mut monitor = None;
        let operations = measure_memory_operations(|| {
            monitor = Some(sampler.monitor());
            sampler.message(&[0x90, 60, 127]);
            for frame in 0..16 {
                assert!(
                    sampler
                        .sample(frame, 1.0)
                        .iter()
                        .all(|sample| sample.is_finite())
                );
            }
            sampler.publish();
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        drop(sampler);
        let monitor_bytes = memory.usage(None).reserved_bytes - baseline;
        assert!(monitor_bytes >= arc_storage_bytes::<[u64; 14]>() as u64);
        assert!(monitor_bytes < retained);
        assert_eq!(monitor.as_ref().unwrap().read().active_notes, 1);
        drop(monitor);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        drop(shared_bank);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn sampler_budget_failure_releases_partial_storage_and_keeps_existing_sampler() {
    let bank = bank(vec![region()], MidiArticulation::default());
    let options = options(2, 4, 1024);
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let memory = AudioMemory::default();
        let shared_bank = memory.resample_bank().unwrap();
        let baseline = memory.usage(None).reserved_bytes;
        let mut existing = Sampler::new(&memory, bank.clone(), None, 100, options).unwrap();
        let retained = memory.usage(None).reserved_bytes;
        let bytes = retained - baseline;
        for allowance in [
            0,
            size_of::<Sampler>() as u64 + u64::from(options.max_message_bytes),
            bytes - 1,
        ] {
            memory.set_limit(category, retained + allowance).unwrap();
            assert!(matches!(
                Sampler::new(&memory, bank.clone(), None, 100, options),
                Err(AudioError::MemoryBudget { .. })
            ));
            assert_eq!(memory.usage(None).reserved_bytes, retained);
            existing.message(&[0x90, 60, 127]);
            assert!(existing.sample(0, 1.0).iter().any(|value| *value > 0.0));
        }
        drop(existing);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        drop(shared_bank);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            Sampler::new(&memory, bank.clone(), None, 100, options),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

#[test]
fn sampler_replay_restores_into_admitted_storage_and_releases_failed_restore() {
    let memory = AudioMemory::default();
    let shared_bank = memory.resample_bank().unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let bank = bank(vec![region()], MidiArticulation::default());
    let mut sampler =
        Sampler::new(&memory, bank.clone(), None, 100, options(2, 1024, 65536)).unwrap();
    sampler.message(&[0x90, 60]);
    let retained = memory.usage(None).reserved_bytes;
    let captured = serde_json::to_value(BorrowedMidiSampler::capture(&sampler)).unwrap();
    drop(sampler);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    let recorded_bank: acacia_audio_midi::bank::recording::RecordedBank =
        serde_json::from_value(captured["bank"].clone()).unwrap();
    let restored_bank = recorded_bank.prepare(&memory).unwrap();
    let bank_bytes = memory.usage(None).reserved_bytes - baseline;
    assert!(bank_bytes > 0);
    drop(restored_bank);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    let retained = retained + bank_bytes;
    let mut schedule = acacia_audio_clock::clock::deadline::ReplaySchedule::new(
        Arc::new(acacia_audio_clock::DspClock::new(100)),
        &acacia_audio_core::AudioMemory::default(),
    );
    memory.set_limit(None, retained - 1).unwrap();
    let recorded: RecordedMidiSampler = serde_json::from_value(captured.clone()).unwrap();
    assert!(matches!(
        recorded.prepare(100, &mut schedule, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(None, retained).unwrap();
    let recorded: RecordedMidiSampler = serde_json::from_value(captured.clone()).unwrap();
    let mut restored = recorded.prepare(100, &mut schedule, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    restored.message(&[127]);
    assert!(restored.sample(0, 1.0).iter().any(|sample| *sample > 0.0));
    drop(restored);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    let mut invalid = captured;
    invalid["decoder"]["running"] = serde_json::json!(255);
    let recorded: RecordedMidiSampler = serde_json::from_value(invalid).unwrap();
    assert!(recorded.prepare(100, &mut schedule, &memory).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(shared_bank);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

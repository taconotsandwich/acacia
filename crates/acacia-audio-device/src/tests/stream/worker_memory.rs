#[cfg(test)]
use acacia_audio_clock::DspClock;
use acacia_audio_core::AudioError;
#[cfg(test)]
use acacia_audio_core::RenderLimits;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use acacia_audio_voice::stream::set::{StreamCounter, StreamPermit, StreamSet};
use acacia_audio_voice::stream::worker::StreamDriver;
use acacia_audio_voice::stream::worker::storage::WorkerStorage;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::Arc;
use std::sync::atomic::Ordering;

#[cfg(feature = "wav")]
use acacia_audio_voice::voice::stream::StreamingVoiceConsumerInternal;

#[cfg(feature = "wav")]
use acacia_audio_clock::clock::dsp_clock::DspClockInternal;

#[test]
fn worker_storage_rejection_precedes_queues_slots_and_thread_creation() {
    let memory = acacia_audio_core::AudioMemory::default();
    let table_memory = acacia_audio_core::AudioMemory::default();
    let table = StreamSet::new(2, AudioDiagnostics::default(), &table_memory).unwrap();
    let table_bytes = table_memory.usage(None).reserved_bytes;
    drop(table);
    let diagnostics = AudioDiagnostics::default();
    let clock = Arc::new(DspClock::new(48_000));
    let (_reclaim_tx, reclaim_rx) =
        reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let fixed_bytes = WorkerStorage::bytes(2);
    for limit in [fixed_bytes - 1, fixed_bytes + table_bytes - 1] {
        memory.set_limit(None, limit).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                StreamDriver::new(
                    1,
                    diagnostics.clone(),
                    reclaim_rx.clone(),
                    Arc::clone(&clock),
                    RenderLimits::new(256, 2),
                    &memory,
                ),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }

    memory.set_limit(None, fixed_bytes + table_bytes).unwrap();
    let driver = StreamDriver::new(
        1,
        diagnostics,
        reclaim_rx,
        clock,
        RenderLimits::new(256, 2),
        &memory,
    )
    .unwrap();
    let retained = Arc::clone(&driver);
    drop(driver);
    retained.shutdown();
    assert_eq!(memory.usage(None).reserved_bytes, fixed_bytes + table_bytes);
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn stream_permit_storage_follows_the_last_outstanding_permit() {
    let memory = acacia_audio_core::AudioMemory::default();
    let bytes = acacia_audio_core::memory::arc_storage_bytes::<StreamCounter>() as u64;
    memory.set_limit(None, bytes - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            StreamCounter::new(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, bytes).unwrap();
    let mut counter = None;
    let operations = measure_memory_operations(|| {
        counter = Some(StreamCounter::new(&memory).unwrap());
    });
    assert_eq!(operations.allocated_bytes, bytes);
    let counter = counter.unwrap();
    let mut permit = None;
    let operations = measure_memory_operations(|| {
        permit = Some(StreamPermit::acquire(&counter, 1).unwrap());
        assert!(matches!(
            StreamPermit::acquire(&counter, 1),
            Err(AudioError::NoVoiceSlot)
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(counter.load(Ordering::Acquire), 1);
    drop(counter);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(permit);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "wav")]
#[test]
fn stopped_worker_storage_follows_weak_decoder_and_priming_owners() {
    let memory = acacia_audio_core::AudioMemory::default();
    let (_reclaim_tx, reclaim_rx) =
        reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let clock = Arc::new(DspClock::new(48_000));
    clock.set_manual_output(true);
    let driver = StreamDriver::new(
        1,
        AudioDiagnostics::default(),
        reclaim_rx,
        clock,
        RenderLimits::new(256, 2),
        &memory,
    )
    .unwrap();
    let weak = Arc::downgrade(&driver.shared);
    let (consumer, _) = driver
        .open(crate::stream_worker_tests::wav_open(
            crate::stream_worker_tests::wav_source(),
            true,
        ))
        .unwrap();
    let priming = consumer.priming_signal();
    drop(driver);
    assert!(
        weak.upgrade().is_none(),
        "retained consumers must not retain the worker"
    );
    drop(weak);
    assert_eq!(
        memory.usage(None).reserved_bytes,
        WorkerStorage::shared_bytes()
    );
    let operations = measure_memory_operations(|| {
        let _ = priming.ready();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(consumer);
    assert_eq!(
        memory.usage(None).reserved_bytes,
        WorkerStorage::shared_bytes()
    );
    drop(priming);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

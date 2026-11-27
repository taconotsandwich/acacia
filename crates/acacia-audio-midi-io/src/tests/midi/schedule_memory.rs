use super::*;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_midi::MidiQueueOptions;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[cfg(feature = "script-bridge")]
#[test]
fn scheduler_copy_admission_precedes_message_allocation() {
    let (audio, _rx) = audio();
    let memory = audio.memory();
    let mut scheduler = MidiScheduler::new(&audio, Default::default()).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let allocations = measure_memory_operations(|| {
        assert!(matches!(
            scheduler.schedule_bytes(0.into(), &[0x90, 60, 127]),
            Err(acacia_audio_core::AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
    assert_eq!(scheduler.status().pending, 0);
    memory.set_limit(None, retained + 3).unwrap();
    let allocations = measure_memory_operations(|| {
        scheduler
            .schedule_bytes(0.into(), &[0x90, 60, 127])
            .unwrap();
    });
    assert_eq!(allocations.allocated_bytes, 3);
    assert_eq!(memory.usage(None).reserved_bytes, retained + 3);
    drop(scheduler.pop_due().unwrap().unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
}

#[test]
fn scheduler_budget_covers_slots_and_retained_dispatch_payloads() {
    let (audio, _rx) = audio();
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let mut scheduler = None;
    let allocations = measure_memory_operations(|| {
        scheduler = Some(
            MidiScheduler::new(
                &audio,
                MidiQueueOptions {
                    capacity: 4,
                    max_bytes: 12,
                },
            )
            .unwrap(),
        );
    });
    let slots = memory.usage(None).reserved_bytes;
    assert_eq!(slots - baseline, allocations.allocated_bytes);
    let mut scheduler = scheduler.unwrap();
    scheduler.schedule(0, note(1)).unwrap();
    let cancel = scheduler.schedule(0, note(2)).unwrap();
    scheduler.schedule(0, note(3)).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, slots + 9);
    let mut dispatched = None;
    let allocations = measure_memory_operations(|| {
        dispatched = Some(scheduler.pop_due().unwrap().unwrap());
    });
    assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, slots + 9);
    assert!(scheduler.cancel(cancel));
    assert_eq!(memory.usage(None).reserved_bytes, slots + 6);
    assert_eq!(scheduler.clear(), 1);
    assert_eq!(memory.usage(None).reserved_bytes, slots + 3);
    drop(scheduler);
    assert_eq!(memory.usage(None).reserved_bytes, baseline + 3);
    assert_eq!(
        dispatched.as_ref().unwrap().message.as_bytes(),
        [0x90, 1, 100]
    );
    drop(dispatched);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn scheduler_budget_denial_preserves_queued_messages_and_releases_capacity_on_retry() {
    let (audio, _rx) = audio();
    let memory = audio.memory();
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let baseline = memory.usage(category).reserved_bytes;
        memory.set_limit(category, baseline).unwrap();
        let allocations = measure_memory_operations(|| {
            assert!(matches!(
                MidiScheduler::new(&audio, Default::default()),
                Err(acacia_audio_core::AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
        memory.set_limit(category, u64::MAX).unwrap();
        let mut scheduler = MidiScheduler::new(&audio, Default::default()).unwrap();
        let slots = memory.usage(category).reserved_bytes;
        memory.set_limit(category, slots + 3).unwrap();
        scheduler.schedule(0, note(60)).unwrap();
        assert!(matches!(
            scheduler.schedule(0, note(61)),
            Err(acacia_audio_core::AudioError::MemoryBudget { .. })
        ));
        assert_eq!(
            (scheduler.status().pending, scheduler.status().rejected),
            (1, 1)
        );
        let event = scheduler.pop_due().unwrap().unwrap();
        assert_eq!(event.message.as_bytes(), [0x90, 60, 100]);
        assert!(matches!(
            scheduler.schedule(0, note(61)),
            Err(acacia_audio_core::AudioError::MemoryBudget { .. })
        ));
        drop(event);
        scheduler.schedule(0, note(62)).unwrap();
        assert_eq!(
            scheduler.pop_due().unwrap().unwrap().message.as_bytes(),
            [0x90, 62, 100]
        );
        drop(scheduler);
        assert_eq!(memory.usage(category).reserved_bytes, baseline);
        memory.set_limit(category, u64::MAX).unwrap();
    }
}

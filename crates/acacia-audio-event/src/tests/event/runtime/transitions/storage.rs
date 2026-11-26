use super::*;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_event_model::EventLayer;

#[test]
fn rejected_predecessor_storage_preserves_jump_and_updates_reuse_its_slot() {
    let mut h = Harness::new(32);
    let id = begin(&mut h, with_transition(false));
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    let memory = h.audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    let position = h.events.timeline_position(id);
    let progress = Arc::as_ptr(
        h.events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .progress
            .as_ref()
            .unwrap(),
    );
    memory
        .set_limit(
            Some(AudioMemoryCategory::Dsp),
            memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        )
        .unwrap();
    assert!(matches!(
        h.events.set_timeline_position(id, 0.25),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(h.events.timeline_position(id), position);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    let request = h.events.instance(id).unwrap().transition.as_ref().unwrap();
    assert_eq!(Arc::as_ptr(request.progress.as_ref().unwrap()), progress);
    assert!(request.previous.is_none());
    assert_eq!(request.seconds, 0.75);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    h.events.set_timeline_position(id, 0.25).unwrap();
    h.tick();
    assert!(
        h.events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .previous
            .is_some()
    );
    let retained = memory.usage(None).reserved_bytes;
    let usage = memory.usage(Some(AudioMemoryCategory::Dsp));
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), usage.reserved_bytes)
        .unwrap();
    for _ in 0..3 {
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        assert_eq!(
            memory
                .usage(Some(AudioMemoryCategory::Dsp))
                .rejected_allocations,
            usage.rejected_allocations
        );
        assert!(h.events.instance(id).unwrap().error().is_none());
    }
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn instrument_copy_admission_is_atomic_and_superseded_storage_is_released() {
    let mut h = Harness::new(32);
    let mut definition = with_transition(false);
    let path = "bridge".repeat(1024);
    definition.timeline.transitions[0].instrument = Some(EventLayer {
        clip: path.clone(),
        volume: 1.0,
        playback_rate: 1.0,
        ..Default::default()
    });
    let id = begin(&mut h, definition);
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    memory
        .set_limit(
            Some(AudioMemoryCategory::Dsp),
            memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        )
        .unwrap();
    assert!(matches!(
        h.events.trigger_transition(id, "to-chorus", None),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(h.events.instance(id).unwrap().transition.is_none());
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > baseline + path.len() as u64);
    let instrument = Arc::as_ptr(
        h.events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .instrument
            .as_ref()
            .unwrap(),
    );
    memory
        .set_limit(
            Some(AudioMemoryCategory::Dsp),
            memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        )
        .unwrap();
    assert!(matches!(
        h.events.trigger_transition(id, "to-chorus", None),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(
        Arc::as_ptr(
            h.events
                .instance(id)
                .unwrap()
                .transition
                .as_ref()
                .unwrap()
                .instrument
                .as_ref()
                .unwrap()
        ),
        instrument
    );
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

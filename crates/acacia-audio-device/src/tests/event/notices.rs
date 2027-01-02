use super::*;
use acacia_audio_clock::clock::scheduling::MAX_PENDING_NOTICES;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::{AudioError, AudioMemory};

fn decision() -> crate::AudioConcurrencyDecision {
    crate::AudioConcurrencyDecision {
        kind: crate::AudioConcurrencyDecisionKind::Rejected,
        playback: crate::AudioConcurrencyPlayback::Voice(acacia_audio_core::AudioVoiceId::from_raw(1)),
        replacement: None,
        owner: None,
        scope: crate::AudioConcurrencyScope::Group,
        name: String::new(),
        reason: crate::AudioConcurrencyReason::CountLimit,
        rule: None,
        dsp_sample: 0,
        sample_rate: 48_000,
    }
}

#[test]
fn notice_names_are_admitted_before_copying_and_follow_single_queue_ownership() {
    let memory = AudioMemory::default();
    let mut notices = Notices::new(&memory).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let name = "rejected-聲".repeat(32);
    for available in [0, name.len() as u64 - 1] {
        memory.set_limit(None, baseline + available).unwrap();
        let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            notices.push_concurrency(decision(), &name);
        });
        assert_eq!(measured.allocations, 0);
        assert_eq!(measured.deallocations, 0);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        assert!(notices.drain().next().is_none());
    }
    assert_eq!(notices.dropped(), 2);
    memory.set_limit(None, baseline + name.len() as u64).unwrap();
    notices.push_concurrency(decision(), &name);
    assert_eq!(memory.usage(None).reserved_bytes, baseline + name.len() as u64);
    let drained = notices.drain().collect::<Vec<_>>();
    assert_eq!(drained.len(), 1);
    assert!(matches!(&drained[0], PendingNotice::ConcurrencyDecision(d) if d.name == name));
    drop(drained);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(notices);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn notice_storage_is_admitted_before_construction_and_released_with_its_owner() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    assert!(matches!(Notices::new(&memory), Err(AudioError::MemoryBudget { .. })));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let notices = Notices::new(&memory).unwrap();
    let used = memory.usage(None).reserved_bytes;
    assert!(used > 0);
    memory.set_limit(None, used).unwrap();
    assert!(matches!(Notices::new(&memory), Err(AudioError::MemoryBudget { .. })));
    assert_eq!(memory.usage(None).reserved_bytes, used);
    drop(notices);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let retry = Notices::new(&memory).unwrap();
    drop(retry);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn bounded_notice_delivery_and_overflow_allocate_nothing_after_admission() {
    let memory = AudioMemory::default();
    let mut notices = Notices::new(&memory).unwrap();
    let used = memory.usage(None).reserved_bytes;
    memory.set_limit(None, used).unwrap();
    let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for index in 0..MAX_PENDING_NOTICES + 5 {
            notices.push(PendingNotice::Marker(AudioMarkerNotice {
                event: AudioEventId::from_raw(1),
                index: index as u32,
                dsp_sample: index as u64,
            }));
        }
        for (offset, notice) in notices.drain().enumerate() {
            assert!(matches!(notice, PendingNotice::Marker(marker) if marker.index as usize == offset + 5));
        }
        let stopped = PendingNotice::EventStopped(AudioEventStoppedNotice {
            event: AudioEventId::from_raw(1),
        });
        notices.push(stopped.clone());
        assert_eq!(notices.drain().next(), Some(stopped));
    });
    assert_eq!(measured.allocations, 0);
    assert_eq!(measured.deallocations, 0);
    assert_eq!(notices.dropped(), 5);
    assert_eq!(memory.usage(None).reserved_bytes, used);
}

#[test]
fn notices_encode_all_audio_variants_into_unified_engine_queue() {
    let mut queue = EngineEventQueue::new();
    let sample_rate = 48_000;
    assert!(publish_notice_to_engine_queue(
        &mut queue,
        &PendingNotice::Marker(AudioMarkerNotice {
            event: AudioEventId::from_raw(7),
            index: 2,
            dsp_sample: 96_000,
        }),
        sample_rate,
        Some(("開頭", 0.5)),
        false,
    ));
    assert!(!publish_notice_to_engine_queue(
        &mut queue,
        &PendingNotice::Marker(AudioMarkerNotice {
            event: AudioEventId::from_raw(7),
            index: 99,
            dsp_sample: 96_000,
        }),
        sample_rate,
        None,
        false,
    ));
    assert!(publish_notice_to_engine_queue(
        &mut queue,
        &PendingNotice::Beat(AudioBeatEvent {
            beat: 4.0,
            bar: 2,
            beat_in_bar: 1,
            dsp_sample: 96_000,
        }),
        sample_rate,
        None,
        false,
    ));
    assert!(AudioOutputDeviceChanged.publish(&mut queue));
    let mut out = [acacia_events::FfiEngineEvent::default(); 8];
    let mut arena = [0u8; 512];
    let info = queue.read_batch(
        acacia_events::EventDrainQuery {
            domain_mask: acacia_events::EventBlock::AUDIO_MASK,
            flags: acacia_events::DRAIN_FLAG_ADVANCE_CURSOR,
            ..Default::default()
        },
        &mut out,
        &mut arena,
    );
    assert_eq!(info.read_count, 3);
    assert_eq!(out[0].event_id, EventId::AUDIO_MARKER.0);
    assert_eq!(out[1].event_id, EventId::AUDIO_BEAT.0);
    assert_eq!(out[2].event_id, EventId::AUDIO_OUTPUT_DEVICE_CHANGED.0);
}

#[path = "watch.rs"]
mod watch;

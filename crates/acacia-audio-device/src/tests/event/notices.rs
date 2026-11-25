use super::*;
use acacia_audio_clock::clock::scheduling::MAX_PENDING_NOTICES;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::{AudioError, AudioMemory};

fn decision() -> crate::ConcurrencyDecision {
    crate::ConcurrencyDecision {
        kind: crate::ConcurrencyDecisionKind::Rejected,
        playback: crate::ConcurrencyPlayback::Voice(acacia_audio_core::VoiceId(1)),
        replacement: None,
        owner: 0,
        scope: crate::ConcurrencyScope::Group,
        name: String::new(),
        reason: crate::ConcurrencyReason::CountLimit,
        rule: None,
        dsp_sample: 0,
        sample_rate: 48_000,
    }
}

#[test]
fn notice_names_are_admitted_before_copying_and_follow_each_engine_owner() {
    let memory = AudioMemory::default();
    let mut notices = Notices::new(&memory).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let name = "rejected-聲".repeat(32);
    for available in [0, name.len() as u64, 2 * name.len() as u64 - 1] {
        memory.set_limit(None, baseline + available).unwrap();
        let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            notices.push_concurrency(decision(), &name);
        });
        assert_eq!(measured.allocations, 0);
        assert_eq!(measured.deallocations, 0);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        assert!(notices.drain_rust().next().is_none());
        assert!(notices.poll_managed_entry().is_none());
    }
    assert_eq!(notices.dropped(), 6);
    memory
        .set_limit(None, baseline + 2 * name.len() as u64)
        .unwrap();
    notices.push_concurrency(decision(), &name);
    assert_eq!(
        memory.usage(None).reserved_bytes,
        baseline + 2 * name.len() as u64
    );
    let managed = notices.poll_managed_entry().unwrap();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        baseline + 2 * name.len() as u64
    );
    let rust = notices.drain_rust().next().unwrap();
    assert!(
        matches!(rust, AudioNotice::ConcurrencyDecision(ref decision) if decision.name == name)
    );
    assert_eq!(
        memory.usage(None).reserved_bytes,
        baseline + name.len() as u64
    );
    drop(notices);
    assert_eq!(memory.usage(None).reserved_bytes, name.len() as u64);
    drop(managed);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn notice_storage_is_admitted_before_construction_and_released_with_its_owner() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    assert!(matches!(
        Notices::new(&memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let notices = Notices::new(&memory).unwrap();
    let used = memory.usage(None).reserved_bytes;
    assert!(used > 0);
    memory.set_limit(None, used).unwrap();
    assert!(matches!(
        Notices::new(&memory),
        Err(AudioError::MemoryBudget { .. })
    ));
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
            notices.push(AudioNotice::Marker {
                event: AudioEventId(1),
                marker: index as u32,
                dsp_sample: index as u64,
            });
        }
        for (offset, notice) in notices.drain_rust().enumerate() {
            assert!(
                matches!(notice, AudioNotice::Marker { marker, .. } if marker as usize == offset + 5)
            );
        }
        for index in 5..MAX_PENDING_NOTICES + 5 {
            assert!(
                matches!(notices.poll_managed_entry().map(|stored| stored.notice), Some(AudioNotice::Marker { marker, .. }) if marker as usize == index)
            );
        }
        assert!(
            notices
                .poll_managed_entry()
                .map(|stored| stored.notice)
                .is_none()
        );
        notices.push_managed(AudioNotice::OutputDeviceChanged);
        assert_eq!(
            notices.poll_managed_entry().map(|stored| stored.notice),
            Some(AudioNotice::OutputDeviceChanged)
        );
    });
    assert_eq!(measured.allocations, 0);
    assert_eq!(measured.deallocations, 0);
    assert_eq!(notices.dropped(), 10);
    assert_eq!(memory.usage(None).reserved_bytes, used);
}

#[path = "watch.rs"]
mod watch;

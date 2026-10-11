use super::*;
use crate::{AudioError, AudioMemory};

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
    let measured = crate::test_allocation::measure_memory_operations(|| {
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
                matches!(notices.poll_managed(), Some(AudioNotice::Marker { marker, .. }) if marker as usize == index)
            );
        }
        assert!(notices.poll_managed().is_none());
        notices.push_managed(AudioNotice::OutputDeviceChanged);
        assert_eq!(
            notices.poll_managed(),
            Some(AudioNotice::OutputDeviceChanged)
        );
    });
    assert_eq!(measured.allocations, 0);
    assert_eq!(measured.deallocations, 0);
    assert_eq!(notices.dropped(), 10);
    assert_eq!(memory.usage(None).reserved_bytes, used);
}

use super::*;
use crate::{AudioError, AudioMemory, AudioMemoryCategory};

#[test]
fn output_history_refuses_before_allocation_and_releases_with_its_owner() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let mut bytes = 0;
    let operations =
        crate::test_allocation::measure_memory_operations(|| {
            match OutputCursor::new(12, &memory) {
                Err(AudioError::MemoryBudget {
                    requested,
                    available: 0,
                    ..
                }) => bytes = requested,
                _ => panic!("output history must be admitted before allocation"),
            }
        });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(bytes >= 12 * 192 * 4);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), bytes)
        .unwrap();
    let cursor = OutputCursor::new(12, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    assert!(matches!(
        OutputCursor::new(1, &memory),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    drop(cursor);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn output_history_rejects_invalid_width_without_allocating() {
    let memory = AudioMemory::default();
    let operations = crate::test_allocation::measure_memory_operations(|| {
        for channels in [0, 65, u16::MAX] {
            assert!(matches!(
                OutputCursor::new(channels, &memory),
                Err(AudioError::InvalidParameter {
                    name: "output history",
                    ..
                })
            ));
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

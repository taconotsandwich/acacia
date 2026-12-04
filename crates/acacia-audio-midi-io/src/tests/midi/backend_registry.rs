use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Receiver(Arc<AtomicUsize>, usize);
impl Drop for Receiver {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn receiver_registry_admits_before_allocating_and_releases_removed_sessions() {
    let memory = AudioMemory::default();
    let other = AudioMemory::default();
    let released = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    let bytes = size_of::<Entry<Receiver>>() as u64;
    memory.set_limit(None, bytes).unwrap();
    let allocations = measure_memory_operations(|| {
        registry.insert(&memory, 1, Receiver(released.clone(), 10)).unwrap();
    });
    assert_eq!(allocations.allocated_bytes, bytes);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let allocations = measure_memory_operations(|| {
        assert!(matches!(
            registry.insert(&memory, 2, Receiver(released.clone(), 20)),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
    assert_eq!(released.load(Ordering::Relaxed), 1);
    registry.insert(&other, 3, Receiver(released.clone(), 30)).unwrap();
    registry.insert(&other, 4, Receiver(released.clone(), 40)).unwrap();
    registry.get_mut(3).unwrap().1 = 31;
    assert_eq!(registry.get_mut(3).unwrap().1, 31);
    registry.remove(3);
    assert!(registry.get_mut(3).is_none());
    assert_eq!(other.usage(None).reserved_bytes, bytes);
    registry.remove(1);
    assert!(registry.get_mut(1).is_none());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    registry.remove(99);
    assert_eq!(registry.get_mut(4).unwrap().1, 40);
    drop(registry);
    assert_eq!(other.usage(None).reserved_bytes, 0);
    assert_eq!(released.load(Ordering::Relaxed), 4);
}

/// Entries form a linked list. Dropping a list far longer than any thread's
/// stack can recurse through must still release every entry.
#[test]
fn dropping_a_long_registry_releases_every_entry_one_at_a_time() {
    const ENTRIES: u64 = 1_000_000;
    let memory = AudioMemory::default();
    let released = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    for id in 0..ENTRIES {
        registry.insert(&memory, id, Receiver(released.clone(), 0)).unwrap();
    }
    drop(registry);
    assert_eq!(released.load(Ordering::Relaxed), ENTRIES as usize);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

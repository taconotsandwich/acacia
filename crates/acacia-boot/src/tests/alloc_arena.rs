use alloc::{boxed::Box, sync::Arc, vec::Vec};
use core::alloc::{GlobalAlloc, Layout};

use crate::ArenaAllocator;

#[test]
fn alloc_free_reuse() {
    let arena = ArenaAllocator::<4096>::new();
    let layout = Layout::from_size_align(32, 8).expect("layout should be valid");
    // SAFETY: the test tracks this allocation and returns it with the same layout.
    let first = unsafe { GlobalAlloc::alloc(&arena, layout) };
    assert!(!first.is_null());
    // SAFETY: first is live and was allocated from arena with layout.
    unsafe { GlobalAlloc::dealloc(&arena, first, layout) };
    // SAFETY: the prior allocation was returned, so this is a fresh tracked allocation.
    let reused = unsafe { GlobalAlloc::alloc(&arena, layout) };
    assert_eq!(reused, first);
    // SAFETY: reused is live and was allocated from arena with layout.
    unsafe { GlobalAlloc::dealloc(&arena, reused, layout) };
}

#[test]
fn alignment_respected() {
    let arena = ArenaAllocator::<16384>::new();
    let layout_64 = Layout::from_size_align(3, 64).expect("layout should be valid");
    let layout_4096 = Layout::from_size_align(3, 4096).expect("layout should be valid");
    // SAFETY: the test tracks this allocation and returns it with the same layout.
    let aligned_64 = unsafe { GlobalAlloc::alloc(&arena, layout_64) };
    // SAFETY: the test tracks this allocation and returns it with the same layout.
    let aligned_4096 = unsafe { GlobalAlloc::alloc(&arena, layout_4096) };
    assert!(!aligned_64.is_null());
    assert!(!aligned_4096.is_null());
    assert_eq!(aligned_64 as usize % 64, 0);
    assert_eq!(aligned_4096 as usize % 4096, 0);
    // SAFETY: aligned_4096 is live and was allocated with layout_4096.
    unsafe { GlobalAlloc::dealloc(&arena, aligned_4096, layout_4096) };
    // SAFETY: aligned_64 is live and was allocated with layout_64.
    unsafe { GlobalAlloc::dealloc(&arena, aligned_64, layout_64) };
}

#[test]
fn oom_returns_null() {
    let arena = ArenaAllocator::<64>::new();
    let layout = Layout::from_size_align(64, 8).expect("layout should be valid");
    // SAFETY: a null result owns no allocation and requires no deallocation.
    let allocation = unsafe { GlobalAlloc::alloc(&arena, layout) };
    assert!(allocation.is_null());
}

#[test]
fn coalesces_neighbours() {
    let arena = ArenaAllocator::<4096>::new();
    let small = Layout::from_size_align(96, 8).expect("layout should be valid");
    let mut allocations = Vec::new();
    loop {
        // SAFETY: each successful allocation is tracked and freed below.
        let allocation = unsafe { GlobalAlloc::alloc(&arena, small) };
        if allocation.is_null() {
            break;
        }
        allocations.push(allocation);
        assert!(allocations.len() * small.size() <= arena.capacity());
    }
    allocations.sort_by_key(|allocation| allocation.addr());
    assert!(allocations.len() >= 3);
    let first = allocations.remove(0);
    let second = allocations.remove(0);

    // SAFETY: first is live and was allocated with small.
    unsafe { GlobalAlloc::dealloc(&arena, first, small) };
    // SAFETY: second is live and was allocated with small.
    unsafe { GlobalAlloc::dealloc(&arena, second, small) };

    let merged = Layout::from_size_align(180, 8).expect("layout should be valid");
    // SAFETY: the test tracks this allocation and returns it with the same layout.
    let allocation = unsafe { GlobalAlloc::alloc(&arena, merged) };
    assert!(!allocation.is_null());
    // SAFETY: allocation is live and was allocated with merged.
    unsafe { GlobalAlloc::dealloc(&arena, allocation, merged) };
    for allocation in allocations {
        // SAFETY: each remaining allocation is live and belongs to this arena.
        unsafe { GlobalAlloc::dealloc(&arena, allocation, small) };
    }
}

#[test]
fn tiny_backing_regions_fail_without_accessing_outside_the_region() {
    fn check<const N: usize>() {
        let arena = ArenaAllocator::<N>::new();
        let layout = Layout::from_size_align(1, 1).unwrap();
        assert_eq!(arena.capacity(), N);
        for _ in 0..2 {
            // SAFETY: a null result owns no allocation.
            assert!(unsafe { arena.alloc(layout) }.is_null());
        }
    }
    check::<0>();
    check::<1>();
    check::<64>();
    check::<256>();
}

#[test]
fn zeroed_and_reallocated_memory_preserves_contents_and_ownership() {
    let first_arena = ArenaAllocator::<16384>::new();
    let second_arena = ArenaAllocator::<4096>::new();
    let initial = Layout::from_size_align(57, 64).unwrap();
    let enlarged = Layout::from_size_align(1024, 64).unwrap();
    // SAFETY: both allocations stay within their stable owning arenas and are
    // returned below; all slice accesses are within their live layouts.
    unsafe {
        let original = first_arena.alloc_zeroed(initial);
        let other = second_arena.alloc(initial);
        assert!(!original.is_null() && !other.is_null());
        assert_eq!(
            core::slice::from_raw_parts(original, initial.size()),
            &[0; 57]
        );
        original.write_bytes(0x35, initial.size());
        other.write_bytes(0xc7, initial.size());
        let grown = first_arena.realloc(original, initial, enlarged.size());
        assert!(!grown.is_null());
        assert_eq!(grown.addr() % enlarged.align(), 0);
        assert_eq!(
            core::slice::from_raw_parts(grown, initial.size()),
            &[0x35; 57]
        );
        let failed = first_arena.realloc(grown, enlarged, first_arena.capacity() * 2);
        assert!(failed.is_null());
        assert_eq!(
            core::slice::from_raw_parts(grown, initial.size()),
            &[0x35; 57]
        );
        assert_eq!(
            core::slice::from_raw_parts(other, initial.size()),
            &[0xc7; 57]
        );
        first_arena.dealloc(grown, enlarged);
        second_arena.dealloc(other, initial);
    }
}

#[test]
fn fully_freed_arena_can_move_before_reuse() {
    let arena = ArenaAllocator::<4096>::new();
    let layout = Layout::from_size_align(128, 32).unwrap();
    // SAFETY: the allocation is returned before moving its backing storage.
    unsafe {
        let allocation = arena.alloc(layout);
        assert!(!allocation.is_null());
        arena.dealloc(allocation, layout);
    }
    let moved = Box::new(arena);
    // SAFETY: the moved arena remains stable throughout the new allocation.
    unsafe {
        let allocation = moved.alloc(layout);
        assert!(!allocation.is_null());
        allocation.write_bytes(0x6a, layout.size());
        assert_eq!(
            core::slice::from_raw_parts(allocation, layout.size()),
            &[0x6a; 128]
        );
        moved.dealloc(allocation, layout);
    }
}

#[test]
fn fully_freed_arena_can_be_reboxed_repeatedly() {
    type Arena = ArenaAllocator<4096>;

    fn unbox(arena: Box<Arena>) -> Arena {
        *arena
    }

    let layout = Layout::from_size_align(128, 32).unwrap();
    let mut arena = Box::new(Arena::new());
    for _ in 0..64 {
        // SAFETY: return the allocation before moving its backing. The next
        // Box may reuse this address with a different allocation provenance.
        unsafe {
            let allocation = arena.alloc(layout);
            assert!(!allocation.is_null());
            allocation.write_bytes(0x6a, layout.size());
            assert_eq!(
                core::slice::from_raw_parts(allocation, layout.size()),
                &[0x6a; 128]
            );
            arena.dealloc(allocation, layout);
        }
        arena = Box::new(unbox(arena));
    }
}

#[test]
fn concurrent_allocations_preserve_disjoint_live_contents() {
    let arena = ArenaAllocator::<65536>::new();
    std::thread::scope(|scope| {
        let barrier = Arc::new(std::sync::Barrier::new(8));
        for worker in 0..8_u8 {
            let arena = &arena;
            let barrier = barrier.clone();
            scope.spawn(move || {
                let layout = Layout::from_size_align(1024, 64).unwrap();
                let mut valid = true;
                for _ in 0..32 {
                    // SAFETY: this worker owns and returns its allocation while
                    // the shared arena remains at a stable address.
                    unsafe {
                        let allocation = arena.alloc(layout);
                        valid &= !allocation.is_null();
                        if !allocation.is_null() {
                            allocation.write_bytes(worker, layout.size());
                        }
                        barrier.wait();
                        if !allocation.is_null() {
                            valid &= core::slice::from_raw_parts(allocation, layout.size())
                                .iter()
                                .all(|&value| value == worker);
                            arena.dealloc(allocation, layout);
                        }
                        barrier.wait();
                    }
                }
                assert!(
                    valid,
                    "allocation failed or a live allocation was overwritten"
                );
            });
        }
    });
}

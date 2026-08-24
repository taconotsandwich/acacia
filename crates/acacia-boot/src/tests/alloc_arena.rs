use core::alloc::{GlobalAlloc, Layout};

use crate::ArenaAllocator;

#[test]
fn alloc_free_reuse() {
    let arena = ArenaAllocator::<256>::new();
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
    let arena = ArenaAllocator::<512>::new();
    let small = Layout::from_size_align(96, 8).expect("layout should be valid");
    // SAFETY: the test tracks each allocation and returns it with the same layout.
    let first = unsafe { GlobalAlloc::alloc(&arena, small) };
    // SAFETY: the test tracks each allocation and returns it with the same layout.
    let second = unsafe { GlobalAlloc::alloc(&arena, small) };
    // SAFETY: the test tracks each allocation and returns it with the same layout.
    let third = unsafe { GlobalAlloc::alloc(&arena, small) };
    assert!(!first.is_null());
    assert!(!second.is_null());
    assert!(!third.is_null());

    // SAFETY: first is live and was allocated with small.
    unsafe { GlobalAlloc::dealloc(&arena, first, small) };
    // SAFETY: second is live and was allocated with small.
    unsafe { GlobalAlloc::dealloc(&arena, second, small) };

    let merged = Layout::from_size_align(180, 8).expect("layout should be valid");
    // SAFETY: the test tracks this allocation and returns it with the same layout.
    let allocation = unsafe { GlobalAlloc::alloc(&arena, merged) };
    assert_eq!(allocation, first);
    // SAFETY: allocation is live and was allocated with merged.
    unsafe { GlobalAlloc::dealloc(&arena, allocation, merged) };
    // SAFETY: third is live and was allocated with small.
    unsafe { GlobalAlloc::dealloc(&arena, third, small) };
}

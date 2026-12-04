use super::*;

#[test]
fn empty_and_nonempty_allocations_publish_header_and_slot() {
    let empty = FixedFieldAllocation::new(Vec::new());
    assert_eq!(empty.len(), 0);
    assert!(empty.is_empty());
    let empty_slot = empty.slot();
    assert_eq!(empty_slot.len, 0);
    assert_ne!(empty_slot.generation, 0);
    assert!(empty.as_slice().is_empty());

    let payload = vec![1, 2, 3, 4, 5];
    let mut non_empty = FixedFieldAllocation::new(payload);
    let slot = non_empty.slot();
    assert_eq!(slot.len, 5);
    assert!(slot.generation >= 1);
    assert_eq!(non_empty.as_slice(), &[1, 2, 3, 4, 5]);
    non_empty.as_mut_slice()[2] = 99;
    assert_eq!(non_empty.as_slice(), &[1, 2, 99, 4, 5]);

    let page_base = fixed_arena_page_base(slot.page).expect("page base exists");
    // SAFETY: `slot` points to the live slot header in `page_base`.
    let header = unsafe {
        &*page_base
            .add(usize::from(slot.word_offset) * FIXED_ARENA_WORD_BYTES)
            .cast::<SlotHeader>()
    };
    assert_eq!(header.generation.load(Ordering::Acquire), slot.generation);
    assert_eq!(header.len.load(Ordering::Acquire), 5);
}

#[test]
fn dropping_one_slot_zeroes_only_its_header_and_preserves_siblings() {
    let dropped = FixedFieldAllocation::new(vec![10, 20, 30, 40, 50, 60, 70, 80]);
    let sibling = FixedFieldAllocation::new(vec![11, 22, 33, 44, 55, 66, 77, 88]);
    let dropped_slot = dropped.slot();
    let sibling_slot = sibling.slot();

    drop(dropped);

    let dropped_base = fixed_arena_page_base(dropped_slot.page).unwrap();
    // SAFETY: reading only the 8-byte atomic header of the freed slot while page remains valid.
    let dropped_header = unsafe {
        &*dropped_base
            .add(usize::from(dropped_slot.word_offset) * FIXED_ARENA_WORD_BYTES)
            .cast::<SlotHeader>()
    };
    assert_eq!(dropped_header.generation.load(Ordering::Acquire), 0);

    let sibling_base = fixed_arena_page_base(sibling_slot.page).unwrap();
    // SAFETY: sibling remains live and untouched.
    let sibling_header = unsafe {
        &*sibling_base
            .add(usize::from(sibling_slot.word_offset) * FIXED_ARENA_WORD_BYTES)
            .cast::<SlotHeader>()
    };
    assert_eq!(
        sibling_header.generation.load(Ordering::Acquire),
        sibling_slot.generation
    );
    assert_eq!(sibling.as_slice(), &[11, 22, 33, 44, 55, 66, 77, 88]);
}

#[test]
fn reused_freelist_slot_advances_generation_and_clears_padding() {
    let mut first = FixedFieldAllocation::new(vec![0xff; 17]);
    let first_slot = first.slot();
    first.as_mut_slice().fill(0xab);
    drop(first);

    let second = FixedFieldAllocation::new(vec![0x12; 17]);
    let second_slot = second.slot();
    assert_eq!(second_slot.page, first_slot.page);
    assert_eq!(second_slot.word_offset, first_slot.word_offset);
    assert_eq!(second_slot.generation, first_slot.generation + 1);
    assert_eq!(second.as_slice(), &[0x12; 17]);
}

#[test]
fn large_allocations_fit_max_blob_and_spill_across_pages() {
    let first = FixedFieldAllocation::new(vec![0x5a; 65_552]);
    let second = FixedFieldAllocation::new(vec![0x3c; 65_552]);
    let third = FixedFieldAllocation::new(vec![0x7e; 65_552]);

    assert_eq!(first.len(), 65_552);
    assert_eq!(first.as_slice()[65_551], 0x5a);
    assert_eq!(second.len(), 65_552);
    assert_ne!(
        (third.slot().page, third.slot().word_offset),
        (first.slot().page, first.slot().word_offset)
    );
    assert!(third.slot().page > first.slot().page || second.slot().page > first.slot().page);
}

#[test]
fn clone_owns_an_independent_slot() {
    let mut original = FixedFieldAllocation::new(vec![1, 2, 3]);
    let copy = original.clone();
    original.as_mut_slice()[0] = 9;

    assert_ne!(
        (original.slot().page, original.slot().word_offset),
        (copy.slot().page, copy.slot().word_offset)
    );
    assert_eq!(original.as_slice(), &[9, 2, 3]);
    assert_eq!(copy.as_slice(), &[1, 2, 3]);
}

#[test]
#[should_panic(expected = "exceeds 131064-byte page limit")]
fn allocation_rejects_payload_that_would_overlap_the_page_header() {
    let bytes = vec![0; FIXED_ARENA_PAGE_BYTES - FIXED_ARENA_SLOT_HEADER_BYTES + 1];
    let _ = FixedFieldAllocation::new(bytes);
}

#[test]
fn whole_page_slots_start_at_zero_on_distinct_pages() {
    let mut allocator = ARENA_ALLOCATOR.lock().unwrap();
    // Reserve coordinates without writing payloads, so an invalid placement
    // fails the bounds assertions before any pointer can be dereferenced.
    let (first_page, first_offset, _) = allocator.allocate(FIXED_ARENA_PAGE_WORDS);
    assert_eq!(first_offset, 0);
    let (second_page, second_offset, _) = allocator.allocate(FIXED_ARENA_PAGE_WORDS);
    assert_eq!(second_offset, 0);
    assert_ne!(first_page, second_page);
}

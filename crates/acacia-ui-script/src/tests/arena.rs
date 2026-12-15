// -----------------------------------------------------------------------
// The message arena: what goes in by reference reads back by reference
// -----------------------------------------------------------------------

#[test]
fn text_written_into_an_arena_reads_back_through_its_reference() {
    let mut arena = UIMessageArena::new();
    let first = arena.push_str("alpha");
    let second = arena.push_str("beta");

    assert_eq!(arena_str(arena.bytes(), first), Some("alpha"));
    assert_eq!(arena_str(arena.bytes(), second), Some("beta"));
    assert_eq!(arena.push_str(""), UiStringRef::EMPTY, "empty text costs no bytes");
    assert_eq!(arena_str(arena.bytes(), UiStringRef::EMPTY), Some(""));
    assert_eq!(
        arena_str(b"ab", second),
        None,
        "a reference past the end of the arena names nothing"
    );
}

#[test]
fn records_written_into_an_arena_read_back_aligned_and_packed() {
    let keys = [UiCollectionKey::integer(3), UiCollectionKey::integer(-4)];
    let size = UiCollectionKey::ABI_SIZE as usize;
    let align = UiCollectionKey::ABI_ALIGN as usize;

    let mut arena = UIMessageArena::new();
    let first = arena.push_slice(&keys);
    assert_eq!(first.offset(), 0);
    assert_eq!(arena.bytes().len(), 2 * size, "the first list starts the arena");
    assert_eq!(arena_slice(arena.bytes(), first), Some(keys.to_vec()));

    let text = arena.push_str("x");
    let second = arena.push_slice(&keys[..1]);
    let start = (2 * size + 1).next_multiple_of(align);
    assert_eq!(second.offset() as usize, start, "a list starts at its alignment");
    assert_eq!(
        arena.bytes().len(),
        start + size,
        "a list ends right after its last record"
    );
    assert_eq!(arena_slice(arena.bytes(), second), Some(vec![keys[0]]));
    assert_eq!(arena_str(arena.bytes(), text), Some("x"));
    assert_eq!(arena_slice(arena.bytes(), first), Some(keys.to_vec()));
}

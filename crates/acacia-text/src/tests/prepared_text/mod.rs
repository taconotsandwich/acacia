use super::*;
/// Prepared text built by hand, as a preparation stage would build it.
fn built(source: &str, pieces: &[(Range<usize>, &str)]) -> PreparedText {
    let mut builder = PreparedTextBuilder::new(source);
    for (range, text) in pieces {
        builder.push(range.clone(), text);
    }
    builder.finish()
}

#[test]
fn verbatim_text_maps_every_offset_to_itself() {
    let prepared = PreparedText::verbatim("héllo");
    assert_eq!(prepared.as_str(), "héllo");
    assert_eq!(prepared.source(), "héllo");
    for offset in 0..=prepared.as_str().len() {
        assert_eq!(prepared.source_offset(offset), offset);
        assert_eq!(prepared.prepared_offset(offset), offset);
    }
    assert_eq!(prepared.runs().len(), 1);
}

#[test]
fn empty_text_maps_to_the_start_of_its_source() {
    let dropped = built("   ", &[]);
    assert!(dropped.is_empty());
    assert_eq!(dropped.source_offset(0), 0);
    assert_eq!(dropped.source_range(0..0), 0..0);
    assert_eq!(dropped.prepared_offset(3), 0);
}

#[test]
fn adjacent_kept_bytes_merge_into_one_run() {
    let prepared = built("abc", &[(0..1, "a"), (1..2, "b"), (2..3, "c")]);
    assert_eq!(prepared.as_str(), "abc");
    assert_eq!(prepared.runs().len(), 1);
    assert_eq!(prepared.runs()[0].prepared, 0..3);
    assert_eq!(prepared.runs()[0].source, 0..3);
}

#[test]
fn collapsed_white_space_spans_the_run_it_replaced() {
    // "a   b" prepared as "a b": the single space stands for three source
    // bytes, so its edges are the edges of the authored run.
    let prepared = built("a   b", &[(0..1, "a"), (1..4, " "), (4..5, "b")]);
    assert_eq!(prepared.as_str(), "a b");
    assert_eq!(prepared.source_range(1..2), 1..4);
    assert_eq!(prepared.source_offset(2), 4);
    assert_eq!(prepared.source_range(2..3), 4..5);
    // Authored offsets inside the collapsed run resolve without landing past
    // the text that follows it.
    assert_eq!(prepared.prepared_offset(1), 1);
    assert_eq!(prepared.prepared_offset(2), 2);
    assert_eq!(prepared.prepared_offset(4), 2);
}

#[test]
fn dropped_source_bytes_snap_forward_to_the_next_kept_byte() {
    let prepared = built("  ab", &[(2..4, "ab")]);
    assert_eq!(prepared.as_str(), "ab");
    assert_eq!(prepared.prepared_offset(0), 0);
    assert_eq!(prepared.prepared_offset(1), 0);
    assert_eq!(prepared.prepared_offset(2), 0);
    assert_eq!(prepared.prepared_offset(3), 1);
    assert_eq!(prepared.source_offset(0), 2);
}

#[test]
fn length_changing_run_lands_on_source_grapheme_boundaries() {
    // A transform that expands one source grapheme into two prepared ones:
    // offsets resolve to source grapheme boundaries rather than to byte
    // positions inside the character the transform replaced.
    let prepared = built("straße", &[(0..4, "stra"), (4..6, "SS"), (6..7, "e")]);
    assert_eq!(prepared.as_str(), "straSSe");
    assert_eq!(prepared.source_offset(4), 4);
    // Between the two prepared graphemes there is no source boundary to land
    // on inside the grapheme, so the offset resolves to its far edge.
    assert_eq!(prepared.source_offset(5), 6);
    assert_eq!(prepared.source_offset(6), 6);
    assert_eq!(prepared.source_range(4..6), 4..6);
    assert_eq!(prepared.prepared_offset(4), 4);
    assert_eq!(prepared.prepared_offset(6), 6);
    // A source offset inside the replaced character rounds down to it.
    assert_eq!(prepared.prepared_offset(5), 4);
}

#[test]
fn inserted_text_covers_no_source_bytes() {
    let prepared = built("ab", &[(0..1, "a"), (1..1, "-"), (1..2, "b")]);
    assert_eq!(prepared.as_str(), "a-b");
    assert_eq!(prepared.source_range(1..2), 1..1);
    assert_eq!(prepared.source_offset(2), 1);
}

#[test]
fn offsets_past_the_end_clamp_instead_of_panicking() {
    let prepared = built("a   b", &[(0..1, "a"), (1..4, " "), (4..5, "b")]);
    assert_eq!(prepared.source_offset(99), 5);
    assert_eq!(prepared.prepared_offset(99), 3);
    assert_eq!(prepared.source_range(99..99), 5..5);
}

#[test]
fn slice_prepared_retains_verbatim_and_collapsed_source_mappings() {
    let prepared = built("a   bc", &[(0..1, "a"), (1..4, " "), (4..6, "bc")]);
    let slice = prepared.slice_prepared(1..3);
    assert_eq!(slice.as_str(), " b");
    assert_eq!(slice.source(), "a   bc");
    assert_eq!(slice.runs().len(), 2);
    assert_eq!(slice.runs()[0].prepared, 0..1);
    assert_eq!(slice.runs()[0].source, 1..4);
    assert!(!slice.runs()[0].verbatim);
    assert_eq!(slice.runs()[1].prepared, 1..2);
    assert_eq!(slice.runs()[1].source, 4..5);
    assert!(slice.runs()[1].verbatim);
    assert_eq!(slice.source_range(0..1), 1..4);
    assert_eq!(slice.source_offset(2), 5);
}

#[test]
fn slice_prepared_clamps_inverted_and_oversized_ranges() {
    let prepared = PreparedText::verbatim("abc");
    let clamped = prepared.slice_prepared(1..99);
    assert_eq!(clamped.as_str(), "bc");
    assert_eq!(clamped.source_offset(0), 1);
    assert_eq!(clamped.source_offset(2), 3);

    let (start, end) = (5, 2);
    let inverted = prepared.slice_prepared(start..end);
    assert!(inverted.is_empty());
    assert!(inverted.runs().is_empty());
}

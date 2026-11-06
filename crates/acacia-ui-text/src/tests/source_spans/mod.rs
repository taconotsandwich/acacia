use super::*;

use crate::preparation::{InlineFragment, InlinePreparation, prepare_inline_fragments};

#[test]
fn a_single_span_resolves_clusters_against_its_own_source() {
    let prepared = PreparedText::verbatim("abc");
    let spans = SourceSpans::single(&prepared);
    let cluster = spans.resolve(1..2);
    assert_eq!(cluster.range, 1..2);
    assert_eq!(cluster.text(), Some("b"));
}

#[test]
fn concatenated_spans_resolve_clusters_against_the_fragment_that_owns_them() {
    let fragments = prepare_inline_fragments(
        &[
            InlineFragment::normal("one "),
            InlineFragment::normal("two"),
        ],
        InlinePreparation::default(),
    );
    let spans = SourceSpans::concatenated(fragments.iter());

    // "one " and "two" concatenate to "one two"; the cluster at prepared 4 is
    // the first byte of the second fragment, not of the joined string.
    let first = spans.resolve(0..1);
    assert_eq!((first.range.clone(), first.text()), (0..1, Some("o")));
    let second = spans.resolve(4..5);
    assert_eq!((second.range.clone(), second.text()), (0..1, Some("t")));
}

#[test]
fn a_collapsed_cluster_resolves_to_the_white_space_it_replaced() {
    let fragments = prepare_inline_fragments(
        &[InlineFragment::normal("a   b")],
        InlinePreparation::default(),
    );
    let spans = SourceSpans::concatenated(fragments.iter());
    let cluster = spans.resolve(1..2);
    assert_eq!(cluster.range, 1..4);
    assert_eq!(cluster.text(), Some("   "));
}

#[test]
fn clusters_past_the_prepared_text_resolve_to_nothing() {
    let prepared = PreparedText::verbatim("ab");
    let spans = SourceSpans::single(&prepared);
    let cluster = spans.resolve(2..3);
    assert_eq!(cluster.range, 0..0);
    assert_eq!(cluster.text(), None);
}

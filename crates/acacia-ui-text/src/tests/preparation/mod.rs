use super::*;

fn prepare(sources: &[&str], options: InlinePreparation) -> Vec<PreparedText> {
    prepare_inline_fragments(sources, options)
}

fn texts(prepared: &[PreparedText]) -> Vec<&str> {
    prepared.iter().map(PreparedText::as_str).collect()
}

#[test]
fn interior_white_space_collapses_and_leading_white_space_drops() {
    let prepared = prepare(&["  a \n\t b  "], InlinePreparation::default());
    assert_eq!(texts(&prepared), ["a b"]);
    // The single prepared space stands for the whole authored run between the
    // two letters, and the dropped leading run is not addressable.
    assert_eq!(prepared[0].source_range(1..2), 3..7);
    assert_eq!(prepared[0].source_range(2..3), 7..8);
    assert_eq!(prepared[0].source_offset(0), 2);
}

#[test]
fn leading_white_space_survives_when_content_precedes_the_group() {
    let prepared = prepare(
        &["  a"],
        InlinePreparation {
            starts_after_content: true,
            preserve_trailing_space: false,
        },
    );
    assert_eq!(texts(&prepared), [" a"]);
    assert_eq!(prepared[0].source_range(0..1), 0..2);
}

#[test]
fn a_space_between_fragments_survives_once_in_the_fragment_that_wrote_it() {
    let prepared = prepare(&["a ", " b"], InlinePreparation::default());
    // One space total, carried by the fragment whose source it came from, so
    // both fragments still map their prepared bytes to their own text.
    assert_eq!(texts(&prepared), ["a", " b"]);
    assert_eq!(prepared[1].source_range(0..1), 0..1);
    assert_eq!(prepared[1].source_range(1..2), 1..2);
}

#[test]
fn white_space_only_fragments_disappear_between_content() {
    let prepared = prepare(&["a", "   ", "b"], InlinePreparation::default());
    assert_eq!(texts(&prepared), ["a", " ", "b"]);
    assert_eq!(prepared[1].source_range(0..1), 0..3);
    assert_eq!(prepared[2].source_range(0..1), 0..1);
}

#[test]
fn trailing_white_space_is_kept_only_when_a_box_follows() {
    let dropped = prepare(&["a  "], InlinePreparation::default());
    assert_eq!(texts(&dropped), ["a"]);

    let kept = prepare(
        &["a  "],
        InlinePreparation {
            starts_after_content: false,
            preserve_trailing_space: true,
        },
    );
    assert_eq!(texts(&kept), ["a "]);
    assert_eq!(kept[0].source_range(1..2), 1..3);
}

#[test]
fn a_group_of_only_white_space_prepares_to_nothing() {
    let prepared = prepare(
        &["  ", "\n"],
        InlinePreparation {
            starts_after_content: false,
            preserve_trailing_space: true,
        },
    );
    assert_eq!(texts(&prepared), ["", ""]);
}

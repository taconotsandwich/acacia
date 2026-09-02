use super::*;

fn prepare(sources: &[&str], options: InlinePreparation) -> Vec<PreparedText> {
    let fragments: Vec<InlineFragment<'_>> = sources
        .iter()
        .copied()
        .map(InlineFragment::normal)
        .collect();
    prepare_inline_fragments(&fragments, options)
}

fn prepare_as(source: &str, white_space: WhiteSpace) -> PreparedText {
    prepare_inline_fragments(
        &[InlineFragment {
            text: source,
            white_space,
        }],
        InlinePreparation::default(),
    )
    .pop()
    .expect("one fragment prepares to one text")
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

#[test]
fn nowrap_collapses_exactly_like_normal() {
    let source = "  a \n\t b  ";
    assert_eq!(
        prepare_as(source, WhiteSpace::Nowrap).as_str(),
        prepare_as(source, WhiteSpace::Normal).as_str(),
    );
}

#[test]
fn preserving_modes_keep_every_space_and_break() {
    for mode in [
        WhiteSpace::Pre,
        WhiteSpace::PreWrap,
        WhiteSpace::BreakSpaces,
    ] {
        let prepared = prepare_as("  a \n  b  ", mode);
        assert_eq!(prepared.as_str(), "  a \n  b  ", "{mode:?}");
        // Nothing was rewritten, so every prepared byte is its own source byte.
        for offset in 0..=prepared.as_str().len() {
            assert_eq!(
                prepared.source_offset(offset),
                offset,
                "{mode:?} at {offset}"
            );
        }
    }
}

#[test]
fn pre_line_keeps_breaks_and_collapses_the_spaces_around_them() {
    let prepared = prepare_as("  a  \n  b  ", WhiteSpace::PreLine);
    assert_eq!(prepared.as_str(), "a\nb");
    // The break starts at the authored newline, and the collapsed runs beside
    // it are not addressable: offsets are boundaries, so each prepared byte
    // spans up to wherever the next surviving byte was authored.
    assert_eq!(prepared.source_offset(1), 5);
    assert_eq!(prepared.source_range(0..1), 2..5);
    assert_eq!(prepared.source_range(1..2), 5..8);
    assert_eq!(prepared.source_range(2..3), 8..9);
}

#[test]
fn a_collapsing_mode_drops_authored_breaks() {
    let prepared = prepare_as("a\nb", WhiteSpace::Normal);
    assert_eq!(prepared.as_str(), "a b");
}

#[test]
fn a_crlf_pair_prepares_to_one_break_covering_both_bytes() {
    let prepared = prepare_as("a\r\nb", WhiteSpace::PreLine);
    assert_eq!(prepared.as_str(), "a\nb");
    assert_eq!(prepared.source_range(1..2), 1..3);
    assert_eq!(prepared.source_range(2..3), 3..4);
}

#[test]
fn a_lone_carriage_return_is_a_segment_break() {
    assert_eq!(prepare_as("a\rb", WhiteSpace::Pre).as_str(), "a\nb");
    assert_eq!(prepare_as("a\rb", WhiteSpace::PreLine).as_str(), "a\nb");
}

#[test]
fn a_preserved_break_restarts_collapsing_in_the_next_fragment() {
    let prepared = prepare_inline_fragments(
        &[
            InlineFragment {
                text: "a\n",
                white_space: WhiteSpace::PreLine,
            },
            InlineFragment::normal("   b"),
        ],
        InlinePreparation::default(),
    );
    // The second fragment starts a fresh line, so its leading run collapses
    // away rather than becoming a separating space.
    assert_eq!(texts(&prepared), ["a\n", "b"]);
}

#[test]
fn preserving_and_collapsing_fragments_mix_without_losing_source_mapping() {
    let prepared = prepare_inline_fragments(
        &[
            InlineFragment::normal("a   "),
            InlineFragment {
                text: "  b",
                white_space: WhiteSpace::Pre,
            },
        ],
        InlinePreparation::default(),
    );
    // The collapsible run has no non-collapsible content to separate it from
    // yet, so it waits; the preserved spaces then flush it as one space.
    assert_eq!(texts(&prepared), ["a ", "  b"]);
    assert_eq!(prepared[0].source_range(1..2), 1..4);
    assert_eq!(prepared[1].source_range(0..3), 0..3);
}

#[test]
fn a_preserved_blank_fragment_survives_on_its_own() {
    let prepared = prepare_as("   \n", WhiteSpace::Pre);
    assert_eq!(prepared.as_str(), "   \n");
}

/// CSS collapses spaces, tabs and segment breaks, and nothing else. The no-break
/// space is content: it keeps its own source bytes, it never merges with the
/// spaces beside it, and it survives to receive word spacing.
#[test]
fn a_no_break_space_is_content_rather_than_collapsible_white_space() {
    let prepared = prepare(&["a \u{a0} b"], InlinePreparation::default());
    assert_eq!(texts(&prepared), ["a \u{a0} b"]);
    // The nbsp counts as emitted content, so the run before it collapses to one
    // space and the run after it does too.
    let prepared = prepare(&["a   \u{a0}   b"], InlinePreparation::default());
    assert_eq!(texts(&prepared), ["a \u{a0} b"]);
}

/// The other Unicode spaces are content for the same reason, so a collapsing
/// mode leaves them exactly where they were authored.
#[test]
fn other_unicode_spaces_survive_a_collapsing_mode() {
    let prepared = prepare(&["a\u{2003}b\u{3000}c"], InlinePreparation::default());
    assert_eq!(texts(&prepared), ["a\u{2003}b\u{3000}c"]);
}

/// A no-break space is not a segment break either, so a mode that preserves
/// breaks has nothing to preserve here.
#[test]
fn a_no_break_space_maps_back_to_its_own_source_bytes() {
    let prepared = prepare(&["a\u{a0}b"], InlinePreparation::default());
    let text = &prepared[0];
    assert_eq!(text.as_str(), "a\u{a0}b");
    // "a" is one byte, the nbsp two, so "b" starts at source byte 3.
    assert_eq!(text.source_offset(1), 1);
    assert_eq!(text.source_offset(3), 3);
}

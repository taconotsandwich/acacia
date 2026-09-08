use unicode_linebreak::{linebreaks, BreakOpportunity};

use super::*;
use crate::prepared_text::PreparedTextBuilder;

/// The prepared text with every inserted joiner removed, which must be the text
/// the suppression started from.
fn without_joiners(text: &PreparedText) -> String {
    text.as_str()
        .chars()
        .filter(|c| !is_word_joiner(*c))
        .collect()
}

/// Every offset that Unicode still allows a break at, ignoring the mandatory
/// break at the end of the text.
fn allowed_breaks(text: &str) -> Vec<usize> {
    linebreaks(text)
        .filter(|(_, kind)| *kind == BreakOpportunity::Allowed)
        .map(|(offset, _)| offset)
        .collect()
}

#[test]
fn latin_words_keep_the_opportunities_between_them() {
    // The only opportunity is after the space, which is between a word and the
    // next one rather than inside either, so there is nothing to suppress and
    // the text is handed to the shaper untouched.
    assert_eq!(
        suppress_word_opportunities(&PreparedText::verbatim("hello world")),
        None
    );
}

#[test]
fn text_with_no_opportunity_at_all_is_left_alone() {
    assert_eq!(
        suppress_word_opportunities(&PreparedText::verbatim("hello")),
        None
    );
    assert_eq!(
        suppress_word_opportunities(&PreparedText::verbatim("")),
        None
    );
}

#[test]
fn a_cjk_run_loses_the_opportunities_inside_it() {
    let text = PreparedText::verbatim("日本語");
    assert_eq!(allowed_breaks(text.as_str()), vec![3, 6]);

    let joined =
        suppress_word_opportunities(&text).expect("a CJK run has opportunities to suppress");
    assert_eq!(joined.as_str(), "日\u{2060}本\u{2060}語");
    assert!(allowed_breaks(joined.as_str()).is_empty());
}

#[test]
fn a_break_a_space_offers_survives_inside_a_cjk_run() {
    // `keep-all` suppresses only the implicit opportunities between letters.
    // Anywhere the author asked for a break, the break stays.
    let text = PreparedText::verbatim("日本 語");
    let joined = suppress_word_opportunities(&text).expect("the two joined characters remain");
    assert_eq!(joined.as_str(), "日\u{2060}本 語");
    assert_eq!(allowed_breaks(joined.as_str()), vec![10]);
}

#[test]
fn punctuation_inside_a_cjk_run_still_breaks() {
    let text = PreparedText::verbatim("日本、語");
    let joined = suppress_word_opportunities(&text).expect("the first pair is joined");
    assert_eq!(joined.as_str(), "日\u{2060}本、語");
    // The comma closes the clause, so the opportunity after it is not one
    // between two letters of a word.
    assert_eq!(allowed_breaks(joined.as_str()), vec![12]);
}

#[test]
fn a_hyphen_keeps_the_break_it_offers() {
    // The opportunity after a hyphen sits between the hyphen and a letter, not
    // between two letters, so `keep-all` leaves an English compound alone.
    assert_eq!(
        suppress_word_opportunities(&PreparedText::verbatim("well-known")),
        None
    );
}

#[test]
fn a_no_break_space_offers_no_opportunity_to_suppress() {
    let text = PreparedText::verbatim("a\u{00A0}b");
    assert!(allowed_breaks(text.as_str()).is_empty());
    assert_eq!(suppress_word_opportunities(&text), None);
}

#[test]
fn a_joiner_stands_for_no_source_bytes() {
    let text = PreparedText::verbatim("日本");
    let joined = suppress_word_opportunities(&text).expect("one opportunity is suppressed");

    let inserted: Vec<_> = joined
        .runs()
        .iter()
        .filter(|run| {
            joined.as_str()[run.prepared.clone()]
                .chars()
                .all(is_word_joiner)
        })
        .collect();
    assert_eq!(inserted.len(), 1);
    assert!(
        inserted[0].source.is_empty(),
        "a joiner is not authored text"
    );
    assert!(!inserted[0].verbatim);
}

#[test]
fn joining_preserves_the_text_and_its_source_mapping() {
    let text = PreparedText::verbatim("日本語のテキスト");
    let joined = suppress_word_opportunities(&text).expect("a CJK run is joined");

    assert_eq!(joined.source(), text.source());
    assert_eq!(without_joiners(&joined), text.as_str());

    // Walking the two prepared texts side by side, every character of the
    // original still reports the source offset it reported before.
    let mut original = 0;
    for (offset, character) in joined.as_str().char_indices() {
        if is_word_joiner(character) {
            continue;
        }
        assert_eq!(
            joined.source_offset(offset),
            text.source_offset(original),
            "character at prepared offset {original} moved"
        );
        assert_eq!(
            joined.source_range(offset..offset + character.len_utf8()),
            text.source_range(original..original + character.len_utf8())
        );
        original += character.len_utf8();
    }
    assert_eq!(original, text.as_str().len());
}

#[test]
fn a_joiner_lands_on_a_grapheme_boundary_of_a_rewritten_run() {
    // A preparation stage that changed the text's length maps by grapheme, so
    // the seam a joiner is pushed at has to be a grapheme boundary of the
    // source rather than an arithmetic offset into it.
    let mut builder = PreparedTextBuilder::new("ｱｲ");
    builder.push(0..6, "アイ");
    let text = builder.finish();
    assert!(!text.runs()[0].verbatim);

    let joined = suppress_word_opportunities(&text).expect("two ideographs are joined");
    assert_eq!(joined.as_str(), "ア\u{2060}イ");
    assert_eq!(joined.runs()[1].source, 3..3);
    assert_eq!(joined.source_offset(6), 3);
}

/// The initial value of both properties, so the default policy is the one a
/// text shapes under when nothing is declared.
#[test]
fn the_default_policy_is_the_one_the_initial_values_resolve_to() {
    assert_eq!(
        BreakPolicy::default(),
        BreakPolicy::resolve(WhiteSpace::Normal, OverflowWrap::Normal, WordBreak::Normal)
    );
    assert_eq!(
        BreakPolicy::default(),
        BreakPolicy {
            breaks: LineBreaks::Opportunities,
            keep_all: false,
        }
    );
}

#[test]
fn a_non_wrapping_white_space_mode_breaks_nowhere() {
    for white_space in [WhiteSpace::Nowrap, WhiteSpace::Pre] {
        assert_eq!(
            BreakPolicy::resolve(white_space, OverflowWrap::Anywhere, WordBreak::BreakAll),
            BreakPolicy {
                breaks: LineBreaks::None,
                keep_all: false,
            },
            "{white_space:?} does not wrap, so nothing decides where it would"
        );
    }
}

#[test]
fn overflow_wrap_decides_whether_a_word_may_be_cut() {
    let resolve = |wrap| BreakPolicy::resolve(WhiteSpace::Normal, wrap, WordBreak::Normal);
    assert_eq!(
        resolve(OverflowWrap::Normal).breaks,
        LineBreaks::Opportunities
    );
    assert_eq!(
        resolve(OverflowWrap::BreakWord).breaks,
        LineBreaks::OpportunitiesOrClusters
    );
    assert_eq!(
        resolve(OverflowWrap::Anywhere).breaks,
        LineBreaks::OpportunitiesOrClusters
    );
}

#[test]
fn break_all_leaves_overflow_wrap_nothing_to_add() {
    for wrap in [
        OverflowWrap::Normal,
        OverflowWrap::BreakWord,
        OverflowWrap::Anywhere,
    ] {
        assert_eq!(
            BreakPolicy::resolve(WhiteSpace::Normal, wrap, WordBreak::BreakAll),
            BreakPolicy {
                breaks: LineBreaks::Clusters,
                keep_all: false,
            }
        );
    }
}

#[test]
fn keep_all_still_takes_the_breaks_overflow_wrap_asks_for() {
    // The two answer different questions: `keep-all` removes the opportunities
    // inside a word, `overflow-wrap` decides what happens when the word that
    // leaves cannot fit anyway.
    assert_eq!(
        BreakPolicy::resolve(WhiteSpace::Normal, OverflowWrap::Normal, WordBreak::KeepAll),
        BreakPolicy {
            breaks: LineBreaks::Opportunities,
            keep_all: true,
        }
    );
    assert_eq!(
        BreakPolicy::resolve(
            WhiteSpace::Normal,
            OverflowWrap::BreakWord,
            WordBreak::KeepAll
        ),
        BreakPolicy {
            breaks: LineBreaks::OpportunitiesOrClusters,
            keep_all: true,
        }
    );
}

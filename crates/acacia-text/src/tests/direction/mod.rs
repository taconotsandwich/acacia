use super::*;
use crate::preparation::{InlineFragment, InlinePreparation, prepare_inline_fragments};

fn verbatim(text: &str) -> PreparedText {
    PreparedText::verbatim(text)
}

/// The marks a directed text opens its paragraphs with.
fn marks(text: &PreparedText) -> usize {
    text.as_str().chars().filter(|c| is_direction_mark(*c)).count()
}

/// Empty text needs no synthetic direction mark, and `unicode-bidi: plaintext`
/// wraps each paragraph in a first-strong isolate instead of injecting LRM/RLM.
#[test]
fn empty_text_needs_no_direction_mark_and_plaintext_isolates_each_paragraph() {
    assert!(directed_text(&verbatim(""), Direction::Rtl, true).is_none());
    assert!(directed_text(&PreparedText::default(), Direction::Ltr, true).is_none());

    let plain = wrap_unicode_bidi(&verbatim("abc\ndef"), Direction::Rtl, UnicodeBidi::Plaintext)
        .expect("plaintext wraps paragraphs");
    assert_eq!(plain.as_str(), "\u{2068}abc\u{2069}\n\u{2068}def\u{2069}");
}

/// One mark opens the text, and one opens every further paragraph in it, which
/// is what the bidirectional algorithm reads the base direction from.
#[test]
fn a_mark_opens_every_paragraph() {
    let one = directed_text(&verbatim("abc"), Direction::Rtl, true).expect("a directed text");
    assert_eq!(marks(&one), 1);
    assert!(one.as_str().starts_with('\u{200f}'), "{:?}", one.as_str());

    let three = directed_text(&verbatim("a\nb\nc"), Direction::Ltr, true).expect("a directed text");
    assert_eq!(marks(&three), 3);
    assert!(three.as_str().starts_with('\u{200e}'));

    // A text that ends on a line ending opens a paragraph the shaper still
    // lays out, so that one is marked too.
    let trailing = directed_text(&verbatim("a\n"), Direction::Ltr, true).expect("a directed text");
    assert_eq!(marks(&trailing), 2);
    assert!(trailing.as_str().ends_with('\u{200e}'));
}

/// A span that continues a paragraph an earlier span opened is not marked at
/// its head, only where a line ending inside it opens the next one.
#[test]
fn a_continuing_span_is_marked_only_where_it_opens_a_paragraph() {
    let continued = directed_text(&verbatim("a\nb"), Direction::Rtl, false).expect("directed");
    assert_eq!(marks(&continued), 1);
    assert!(!continued.as_str().starts_with('\u{200f}'));
    assert!(continued.as_str().starts_with('a'));
}

/// The marks stand for no source bytes, so every source offset still reaches
/// the same text and every prepared offset still reports the same source.
#[test]
fn the_marks_move_no_source_position() {
    let plain = verbatim("abc\ndef");
    let directed = directed_text(&plain, Direction::Rtl, true).expect("a directed text");

    assert_eq!(directed.source(), plain.source());
    for source in 0..=plain.source().len() {
        let prepared = directed.prepared_offset(source);
        assert_eq!(
            directed.source_offset(prepared),
            source,
            "source offset {source} should survive the marks"
        );
        let reached: String = directed.as_str()[prepared..]
            .chars()
            .filter(|character| !is_direction_mark(*character))
            .collect();
        assert_eq!(
            reached,
            plain.as_str()[plain.prepared_offset(source)..],
            "source offset {source} should reach the same text"
        );
    }
}

/// Preparation's own mapping is kept run for run, so text whose prepared form
/// is not its source still resolves the way it did before it was directed.
#[test]
fn a_collapsed_text_keeps_the_mapping_preparation_gave_it() {
    let plain = prepare_inline_fragments(&[InlineFragment::normal("  a   b  ")], InlinePreparation::default())
        .pop()
        .expect("one fragment prepares to one text");
    let directed = directed_text(&plain, Direction::Ltr, true).expect("a directed text");

    assert_eq!(directed.as_str().trim_start_matches(is_direction_mark), plain.as_str());
    for source in 0..=plain.source().len() {
        assert_eq!(
            directed.source_offset(directed.prepared_offset(source)),
            plain.source_offset(plain.prepared_offset(source)),
            "source offset {source} should resolve as it did"
        );
    }
}

/// Unicode bidirectional algorithm P2 and P3: the first character of class L,
/// R or AL decides, and characters inside an isolate do not, whether the
/// isolate is closed or runs to the end of the text.
#[test]
fn the_first_strong_character_outside_isolates_gives_the_direction() {
    for (text, direction) in [
        ("", None),
        ("123 !?", None),
        ("abc \u{05d0}", Some(Direction::Ltr)),
        ("12 \u{05d0}bc", Some(Direction::Rtl)),
        ("\u{0627}bc", Some(Direction::Rtl)),
        ("\u{2067}abc\u{2069}\u{05d0}", Some(Direction::Rtl)),
        (
            "\u{2066}\u{2068}\u{05d0}\u{2069}x\u{2069}\u{05d1}",
            Some(Direction::Rtl),
        ),
        ("\u{2069}\u{2069}\u{2068}x\u{2069}\u{05d0}", Some(Direction::Rtl)),
        ("\u{2068}abc", None),
        ("\u{200f}abc", Some(Direction::Rtl)),
        ("\n\u{05d0}", Some(Direction::Rtl)),
    ] {
        assert_eq!(first_strong_direction(text), direction, "{text:?}");
    }
}

/// The controls each `unicode-bidi` opens and closes an inline box's content
/// with (CSS Writing Modes 3 §2.4.2); `normal` opens none.
#[test]
fn each_unicode_bidi_value_opens_and_closes_its_controls() {
    let controls = |direction, unicode_bidi| bidi_controls(direction, unicode_bidi);
    assert_eq!(controls(Direction::Rtl, UnicodeBidi::Normal), None);
    assert_eq!(
        controls(Direction::Ltr, UnicodeBidi::Embed),
        Some(("\u{202a}", "\u{202c}"))
    );
    assert_eq!(
        controls(Direction::Rtl, UnicodeBidi::Embed),
        Some(("\u{202b}", "\u{202c}"))
    );
    assert_eq!(
        controls(Direction::Ltr, UnicodeBidi::Isolate),
        Some(("\u{2066}", "\u{2069}"))
    );
    assert_eq!(
        controls(Direction::Rtl, UnicodeBidi::Isolate),
        Some(("\u{2067}", "\u{2069}"))
    );
    assert_eq!(
        controls(Direction::Ltr, UnicodeBidi::BidiOverride),
        Some(("\u{202d}", "\u{202c}"))
    );
    assert_eq!(
        controls(Direction::Rtl, UnicodeBidi::BidiOverride),
        Some(("\u{202e}", "\u{202c}"))
    );
    assert_eq!(
        controls(Direction::Ltr, UnicodeBidi::IsolateOverride),
        Some(("\u{2066}\u{202d}", "\u{202c}\u{2069}"))
    );
    assert_eq!(
        controls(Direction::Rtl, UnicodeBidi::IsolateOverride),
        Some(("\u{2067}\u{202e}", "\u{202c}\u{2069}"))
    );
    for direction in [Direction::Ltr, Direction::Rtl] {
        assert_eq!(
            controls(direction, UnicodeBidi::Plaintext),
            Some(("\u{2068}", "\u{2069}"))
        );
    }
}

/// Spans at levels: the base mark opens the text, one override is opened per
/// level raised and one closed per level dropped, and nothing is written
/// between spans that stay at one level.
#[test]
fn leveled_spans_change_level_only_where_their_levels_differ() {
    let texts = [verbatim("a"), verbatim("b"), verbatim("c"), verbatim("d")];
    let refs: Vec<&PreparedText> = texts.iter().collect();
    let leveled = leveled_texts(&refs, &[0, 2, 2, 1], Direction::Ltr);
    let written: Vec<&str> = leveled
        .iter()
        .zip(&texts)
        .map(|(leveled, text)| leveled.as_ref().unwrap_or(text).as_str())
        .collect();
    assert_eq!(written, ["\u{200e}a", "\u{202e}\u{202d}b", "c", "\u{202c}d"]);
    assert!(leveled[2].is_none(), "a span that keeps the level is left as it is");
}

/// A line ending ends every embedding (UAX #9 X8), so the paragraph after it
/// is marked and raised to the span's level again; a level below the base is
/// the base.
#[test]
fn a_leveled_span_is_raised_again_after_a_line_ending() {
    let text = verbatim("a\nb");
    let leveled = leveled_texts(&[&text], &[1], Direction::Ltr);
    let written = leveled[0].as_ref().expect("a raised span is rewritten");
    assert_eq!(written.as_str(), "\u{200e}\u{202e}a\n\u{200e}\u{202e}b");
    assert_eq!(written.source(), text.source());
    assert_eq!(written.source_offset(written.as_str().len()), text.source().len());

    let below = leveled_texts(&[&verbatim("x")], &[0], Direction::Rtl);
    assert_eq!(below[0].as_ref().map(PreparedText::as_str), Some("\u{200f}x"));
}

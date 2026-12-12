//! Rich spans that state the embedding level they resolved to over a
//! paragraph wider than the text shaped (UAX #9, CSS Writing Modes 3 §2.4):
//! each shapes in its level's direction whatever its own text would resolve
//! to, and spans at one level shape as one run.

use acacia_ui_style::{Direction, FontStyle};

use super::*;
use crate::{RichShapingOptions, RichSpan};

/// A Hebrew letter. The test font does not draw it; the bidirectional
/// algorithm reads its direction all the same.
const ALEF: &str = "\u{05d0}";

fn at_level(text: &PreparedText, level: u8, metadata: usize) -> RichSpan<'_> {
    RichSpan {
        bidi_level: Some(level),
        ..RichSpan::from(ShapingSpan {
            text,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata,
        })
    }
}

fn shape_spans(fs: &mut FontSystem, spans: &[RichSpan<'_>], direction: Direction) -> ShapedText {
    let mut shaper = TextShaper::new(fs, 16.0, 20.0);
    let options = RichShapingOptions {
        direction,
        ..RichShapingOptions::default()
    };
    shaper.shape_rich_styled(fs, spans, options, 500.0)
}

/// The source start of every glyph on `line`, left to right.
fn visual_sources(line: &ShapedLine) -> Vec<usize> {
    let mut glyphs: Vec<&ShapedGlyph> = line.glyphs.iter().collect();
    glyphs.sort_by(|a, b| a.layout_x.total_cmp(&b.layout_x));
    glyphs.iter().map(|glyph| glyph.source_start).collect()
}

#[test]
fn a_span_shapes_in_the_direction_of_its_level() {
    let mut fs = FontSystem::new();
    let text = verbatim("abc");

    let odd = shape_spans(&mut fs, &[at_level(&text, 1, 0)], Direction::Ltr);
    assert_eq!(
        visual_sources(&odd.lines[0]),
        [2, 1, 0],
        "an odd level lays Latin out right to left"
    );
    assert!(odd.lines[0].glyphs.iter().all(|glyph| glyph.bidi_level == 1));
    assert!(!odd.lines[0].rtl, "the paragraph keeps the direction it was given");

    let even = shape_spans(&mut fs, &[at_level(&text, 0, 0)], Direction::Ltr);
    assert_eq!(visual_sources(&even.lines[0]), [0, 1, 2]);
    assert!(even.lines[0].glyphs.iter().all(|glyph| glyph.bidi_level == 0));
}

/// The test font joins `==` into one ligature only when both signs shape in
/// one run.
#[test]
fn spans_at_one_level_shape_as_one_run() {
    let mut fs = FontSystem::new();
    let glyph_ids = |shaped: &ShapedText| -> Vec<u16> {
        let mut glyphs: Vec<&ShapedGlyph> = shaped.lines[0].glyphs.iter().collect();
        glyphs.sort_by(|a, b| a.layout_x.total_cmp(&b.layout_x));
        glyphs.iter().map(|glyph| glyph.glyph_id).collect()
    };
    let whole_text = verbatim("a==b");
    let (head, tail) = (verbatim("a="), verbatim("=b"));

    let whole = glyph_ids(&shape_spans(&mut fs, &[at_level(&whole_text, 2, 0)], Direction::Rtl));
    let joined = glyph_ids(&shape_spans(
        &mut fs,
        &[at_level(&head, 2, 0), at_level(&tail, 2, 1)],
        Direction::Rtl,
    ));
    let apart = glyph_ids(&shape_spans(
        &mut fs,
        &[at_level(&head, 2, 0), at_level(&tail, 4, 1)],
        Direction::Rtl,
    ));
    assert_eq!(joined, whole, "two spans at one level shape as the one run they form");
    assert_ne!(apart, whole, "a change of level ends the run");
}

/// The base mark opens the text even when its first span sits above the
/// base, so the paragraph keeps the direction it was given.
#[test]
fn the_paragraph_keeps_its_direction_whatever_level_the_first_span_is_at() {
    let mut fs = FontSystem::new();
    let (latin, hebrew) = (verbatim("abc"), verbatim(ALEF));
    let shaped = shape_spans(
        &mut fs,
        &[at_level(&latin, 2, 0), at_level(&hebrew, 1, 1)],
        Direction::Rtl,
    );
    let line = &shaped.lines[0];
    assert!(line.rtl, "the paragraph reads right to left");
    let first = |metadata: usize| {
        line.glyphs
            .iter()
            .filter(|glyph| glyph.metadata == metadata)
            .map(|glyph| glyph.layout_x)
            .fold(f32::MAX, f32::min)
    };
    assert!(
        first(1) < first(0),
        "the span written first is the rightmost of a right-to-left line"
    );
}

/// A line ending ends every embedding, and the paragraph after it is raised
/// back to the span's level.
#[test]
fn a_span_keeps_its_level_past_a_line_ending() {
    let mut fs = FontSystem::new();
    let text = verbatim("ab\ncd");
    let shaped = shape_spans(&mut fs, &[at_level(&text, 1, 0)], Direction::Ltr);

    let [first, second] = shaped.lines.as_slice() else {
        panic!("two paragraphs, got {} lines", shaped.lines.len());
    };
    assert_eq!(visual_sources(first), [1, 0]);
    assert_eq!(visual_sources(second), [4, 3]);
    assert!(
        first
            .glyphs
            .iter()
            .chain(&second.glyphs)
            .all(|glyph| glyph.bidi_level == 1)
    );
}

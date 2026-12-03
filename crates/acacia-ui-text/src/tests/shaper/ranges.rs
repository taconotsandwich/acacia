//! What the ranges a script put classes on change in a shape: the weight of
//! their glyphs and the metadata paint reads their colour from, and nothing
//! else.

use super::*;
use acacia_ui_style::RangeClass;

fn class(weight: Option<u16>) -> RangeClass {
    RangeClass {
        font_weight: weight,
        ..RangeClass::default()
    }
}

fn shape_ranges(text: &str, ranges: &[ClassedRange], letter_spacing: f32) -> ShapedText {
    let mut fonts = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fonts, 24.0, 30.0);
    shaper.shape(
        &mut fonts,
        &verbatim(text),
        TextAttributes {
            ranges,
            letter_spacing,
            ..TextAttributes::default()
        },
        f32::INFINITY,
    )
}

fn range(source: std::ops::Range<usize>, weight: Option<u16>) -> ClassedRange {
    ClassedRange {
        source,
        class: class(weight),
    }
}

/// Each glyph's source start and metadata, line by line.
fn marks(shaped: &ShapedText) -> Vec<Vec<(usize, usize)>> {
    shaped
        .lines
        .iter()
        .map(|line| {
            line.glyphs
                .iter()
                .map(|glyph| (glyph.source_start, glyph.metadata))
                .collect()
        })
        .collect()
}

#[test]
fn a_range_marks_its_glyphs_and_carries_its_class() {
    let ranges = [range(1..3, None), range(4..5, Some(700))];
    let shaped = shape_ranges("abcdef", &ranges, 0.0);
    assert_eq!(
        marks(&shaped),
        vec![vec![(0, 0), (1, 1), (2, 1), (3, 0), (4, 2), (5, 0)]]
    );
    assert_eq!(shaped.ranges, vec![class(None), class(Some(700))]);
}

#[test]
fn a_range_without_a_weight_shapes_as_the_text_does_without_it() {
    for spacing in [0.0, 2.0] {
        let plain = shape_ranges("one two", &[], spacing);
        let ranged = shape_ranges("one two", &[range(2..5, None)], spacing);
        assert_eq!(ranged.width, plain.width, "letter spacing {spacing}");
        let positions =
            |shaped: &ShapedText| -> Vec<f32> { shaped.lines[0].glyphs.iter().map(|g| g.layout_x).collect() };
        assert_eq!(positions(&ranged), positions(&plain));
        assert!(plain.ranges.is_empty());
    }
}

#[test]
fn a_range_weight_shapes_its_glyphs_in_that_weight() {
    let shaped = shape_ranges("iWm", &[range(1..2, Some(700))], 0.0);
    let weights: Vec<u16> = shaped.lines[0].glyphs.iter().map(|glyph| glyph.font_weight.0).collect();
    assert_eq!(weights, vec![400, 700, 400]);
    let plain = shape_ranges("iWm", &[], 0.0);
    assert!(
        shaped.width > plain.width,
        "the bold glyph is wider: {} against {}",
        shaped.width,
        plain.width
    );
}

#[test]
fn a_range_splits_the_decoration_runs_it_covers() {
    let shaped = shape_ranges("abcdef", &[range(2..4, None)], 0.0);
    let runs: Vec<usize> = shaped.lines[0].decorations.iter().map(|run| run.metadata).collect();
    assert_eq!(runs, vec![0, 1, 0]);
}

/// A field puts its caret on the blank line a trailing newline opens, so text
/// with ranges keeps that line as text without them does.
#[test]
fn ranges_keep_the_lines_line_endings_open() {
    let ranges = [range(1..4, None)];
    let shaped = shape_ranges("ab\ncd\n", &ranges, 1.0);
    let plain = shape_ranges("ab\ncd\n", &[], 0.0);
    assert_eq!(shaped.lines.len(), plain.lines.len());
    assert_eq!(shaped.lines.len(), 3);
    assert_eq!(marks(&shaped), vec![vec![(0, 0), (1, 1)], vec![(3, 1), (4, 0)], vec![]]);
}

/// A range is kept against the text it was put on, which may have changed
/// since; its edges are clamped to what the text now is.
#[test]
fn a_range_past_the_text_or_inside_a_character_is_clamped() {
    let shaped = shape_ranges("aéb", &[range(2..99, None)], 0.0);
    assert_eq!(marks(&shaped), vec![vec![(0, 0), (1, 1), (3, 1)]]);
    let shaped = shape_ranges("ab", &[range(5..9, None)], 0.0);
    assert_eq!(marks(&shaped), vec![vec![(0, 0), (1, 0)]]);
}

/// A range the text has since shrunk out from under is clamped to the text's
/// end, where nothing is left for it to cover: it makes no piece of its own,
/// so the text shapes in the one piece it would with no range on it.
#[test]
fn a_range_with_nothing_left_to_cover_makes_no_piece() {
    let text = verbatim("abc");
    assert_eq!(crate::text_ranges::segments(&text, &[range(5..9, None)]), [(0..3, 0)]);
}

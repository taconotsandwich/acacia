//! Where a line is cut when it does not fit its box, what the ellipsis stands
//! for, and what a caret in the elided text resolves to.

use super::*;
use crate::line_break::LineBreaks;

const ELLIPSIS: &str = "\u{2026}";

fn nowrap() -> BreakPolicy {
    BreakPolicy {
        breaks: LineBreaks::None,
        keep_all: false,
    }
}

/// Shape `text` at `max_width` under `breaks`, cutting the lines that do not
/// fit a box `overflow` wide.
fn shape_overflowing(
    fs: &mut FontSystem,
    text: &str,
    breaks: BreakPolicy,
    overflow: LineOverflow,
    max_width: f32,
) -> ShapedText {
    let mut shaper = TextShaper::new(fs, 16.0, 20.0);
    let attributes = TextAttributes {
        breaks,
        overflow,
        ..TextAttributes::default()
    };
    shaper.shape(fs, &verbatim(text), attributes, max_width)
}

/// The glyph the shaping font draws U+2026 with, so a test can tell the
/// ellipsis apart from the text it ends.
fn ellipsis_glyph_id(fs: &mut FontSystem) -> u16 {
    let mut shaper = TextShaper::new(fs, 16.0, 20.0);
    let shaped = shaper.shape(fs, &verbatim(ELLIPSIS), TextAttributes::default(), 500.0);
    shaped.lines[0].glyphs[0].glyph_id
}

fn line_extent(line: &ShapedLine) -> (f32, f32) {
    let start = line
        .glyphs
        .iter()
        .map(|glyph| glyph.layout_x)
        .fold(f32::INFINITY, f32::min);
    let end = line
        .glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(f32::NEG_INFINITY, f32::max);
    (start, end)
}

#[test]
fn a_line_that_fits_its_box_is_left_alone() {
    let mut fs = FontSystem::new();
    let clipped = shape_overflowing(&mut fs, "abc", nowrap(), LineOverflow::Clip, 500.0);
    let elided = shape_overflowing(&mut fs, "abc", nowrap(), LineOverflow::Ellipsis { width: 500.0 }, 500.0);

    assert_eq!(elided.lines[0].glyphs.len(), clipped.lines[0].glyphs.len());
    assert!((elided.width - clipped.width).abs() <= 0.01);
}

/// `clip` is the initial value and has to shape exactly as no elision at all
/// does, overflow and all.
#[test]
fn clip_leaves_the_overflowing_clusters_where_they_shaped() {
    let mut fs = FontSystem::new();
    let text = "aaaaaaaaaaaaaaaaaaaa";
    let clipped = shape_overflowing(&mut fs, text, nowrap(), LineOverflow::Clip, 500.0);

    let (_, end) = line_extent(&clipped.lines[0]);
    assert!(end > 60.0, "the text should overflow a 60px box, reached {end}");
    assert_eq!(clipped.lines[0].glyphs.len(), text.len());
}

#[test]
fn an_overflowing_line_ends_with_an_ellipsis_inside_the_box() {
    let mut fs = FontSystem::new();
    let ellipsis = ellipsis_glyph_id(&mut fs);
    assert_ne!(ellipsis, 0, "the shaping font should draw an ellipsis");

    let text = "aaaaaaaaaaaaaaaaaaaa";
    let elided = shape_overflowing(&mut fs, text, nowrap(), LineOverflow::Ellipsis { width: 60.0 }, 500.0);

    let line = &elided.lines[0];
    assert_eq!(
        line.glyphs.last().expect("the line keeps glyphs").glyph_id,
        ellipsis,
        "the cut line should end with the ellipsis"
    );
    assert!(
        line.glyphs.len() < text.len(),
        "the ellipsis should replace clusters rather than join them"
    );
    let (start, end) = line_extent(line);
    assert!(
        end - start <= 60.0 + 0.01,
        "the ellipsis has to stay inside the box, line reached {}",
        end - start
    );
    assert!(
        elided.width <= 60.0 + 0.01,
        "the cut line's width is the width the text reports, got {}",
        elided.width
    );
}

/// The ellipsis is one glyph however much text it replaced, and every source
/// offset it swallowed resolves to a caret inside it rather than to nothing.
#[test]
fn the_ellipsis_stands_for_the_source_it_replaced() {
    let mut fs = FontSystem::new();
    let text = "aaaaaaaaaaaaaaaaaaaa";
    let elided = shape_overflowing(&mut fs, text, nowrap(), LineOverflow::Ellipsis { width: 60.0 }, 500.0);

    let line = &elided.lines[0];
    let ellipsis = *line.glyphs.last().expect("the line keeps glyphs");
    let kept = line.glyphs[line.glyphs.len() - 2];
    assert_eq!(
        (ellipsis.source_start, ellipsis.source_end),
        (kept.source_end, text.len()),
        "the ellipsis should cover exactly the clusters it replaced"
    );

    let seam = line.caret_offset_x(text, ellipsis.source_start);
    let last = line.caret_offset_x(text, text.len());
    assert!((seam - ellipsis.layout_x).abs() <= 0.01);
    assert!((last - (ellipsis.layout_x + ellipsis.advance_width)).abs() <= 0.01);
    let mut previous = seam;
    for caret in ellipsis.source_start..=text.len() {
        let x = line.caret_offset_x(text, caret);
        assert!(
            x >= previous - 0.01 && x <= last + 0.01,
            "a caret at {caret} left the ellipsis, at {x}"
        );
        previous = x;
    }
}

/// Only the lines that overflow are cut: wrapping text stays whole, because
/// every line the breaker produced already fits.
#[test]
fn wrapped_lines_that_fit_are_not_cut() {
    let mut fs = FontSystem::new();
    let ellipsis = ellipsis_glyph_id(&mut fs);
    let elided = shape_overflowing(
        &mut fs,
        "aaaa bbbb cccc dddd",
        BreakPolicy::default(),
        LineOverflow::Ellipsis { width: 60.0 },
        60.0,
    );

    assert!(elided.lines.len() > 1, "the text should wrap");
    assert!(
        !elided
            .lines
            .iter()
            .flat_map(|line| &line.glyphs)
            .any(|glyph| glyph.glyph_id == ellipsis),
        "no wrapped line overflows the box, so none should be cut"
    );
}

/// A right-to-left line runs the other way, so the box cuts its left edge and
/// the ellipsis goes there.
#[test]
fn a_right_to_left_line_is_cut_at_its_left_edge() {
    let mut fs = FontSystem::new();
    let ellipsis = ellipsis_glyph_id(&mut fs);
    let text = "אבגדהוזחטיכלמנסעפצקרשת";
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let attributes = TextAttributes {
        breaks: nowrap(),
        direction: Direction::Rtl,
        overflow: LineOverflow::Ellipsis { width: 60.0 },
        ..TextAttributes::default()
    };
    let elided = shaper.shape(&mut fs, &verbatim(text), attributes, 500.0);

    let line = &elided.lines[0];
    assert!(line.rtl, "the text should shape as a right-to-left line");
    let end_glyph = line.glyphs.last().expect("the line keeps glyphs");
    assert_eq!(
        end_glyph.glyph_id, ellipsis,
        "the ellipsis should sit at the visual end, which is the left edge"
    );
    assert!(
        line.glyphs.iter().all(|glyph| glyph.layout_x >= end_glyph.layout_x),
        "the ellipsis should be the leftmost glyph on the line"
    );
    let (start, end) = line_extent(line);
    assert!(end - start <= 60.0 + 0.01);
}

/// The ellipsis a rich shape ends a line with belongs to the span the box cut,
/// so the run it continues keeps its own glyphs together.
#[test]
fn a_rich_line_is_cut_in_the_span_the_box_reaches() {
    let mut fs = FontSystem::new();
    let ellipsis = ellipsis_glyph_id(&mut fs);
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let head = verbatim("aaaa");
    let tail = verbatim("bbbbbbbbbbbbbbbb");
    let spans = [
        ShapingSpan {
            text: &head,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata: 3,
        },
        ShapingSpan {
            text: &tail,
            family: None,
            font_size: 16.0,
            line_height: 20.0,
            weight: 400,
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata: 5,
        },
    ];

    let shaped = shaper.shape_rich(
        &mut fs,
        &spans,
        nowrap(),
        Direction::Ltr,
        LineOverflow::Ellipsis { width: 60.0 },
        500.0,
    );
    let line = &shaped.lines[0];
    let cut = *line.glyphs.last().expect("the line keeps glyphs");
    assert_eq!(cut.glyph_id, ellipsis);
    assert_eq!(
        cut.metadata, 5,
        "the box reaches into the second span, so the ellipsis belongs to it"
    );
    assert!(
        cut.source_end <= tail.source().len(),
        "the ellipsis addresses its own span's source, not the concatenation"
    );
}

/// On a right-to-left line, the visual end is the left edge, so cutting past
/// the left span picks the right span's ellipsis style.
#[test]
fn a_rich_rtl_line_is_cut_in_the_span_the_box_reaches() {
    let mut fs = FontSystem::new();
    let ellipsis = ellipsis_glyph_id(&mut fs);
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let head = verbatim("אבגדהוזחטי");
    let tail = verbatim("כל");
    let span = |text, metadata| ShapingSpan {
        text,
        family: None,
        font_size: 16.0,
        line_height: 20.0,
        weight: 400,
        style: FontStyle::Normal,
        letter_spacing: 0.0,
        word_spacing: 0.0,
        metadata,
    };
    let spans = [span(&head, 3), span(&tail, 5)];

    let clipped = shaper.shape_rich(&mut fs, &spans, nowrap(), Direction::Rtl, LineOverflow::Clip, 500.0);
    let (start, end) = line_extent(&clipped.lines[0]);
    let tail_right = clipped.lines[0]
        .glyphs
        .iter()
        .filter(|glyph| glyph.metadata == 5)
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(start, f32::max);
    let width = end - tail_right - 0.5;

    let elided = shaper.shape_rich(
        &mut fs,
        &spans,
        nowrap(),
        Direction::Rtl,
        LineOverflow::Ellipsis { width },
        500.0,
    );
    let cut = *elided.lines[0].glyphs.first().expect("the line keeps glyphs");
    assert_eq!(cut.glyph_id, ellipsis);
    assert_eq!(
        cut.metadata, 3,
        "the box cuts past the second span into the first, so the ellipsis belongs to it"
    );
}

use acacia_ui_style::{Direction, OverflowWrap, TextAlign, UnicodeBidi, WhiteSpace, WordBreak};

use super::*;
use crate::preparation::{InlineFragment, InlinePreparation, prepare_inline_fragments};
use crate::{RichShapingOptions, RichSpan};

#[test]
fn text_indent_offsets_first_line_and_narrows_first_line_wrapping() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let attrs = TextAttributes {
        text_indent: 40.0,
        ..TextAttributes::default()
    };
    let shaped = shaper.shape(&mut fs, &verbatim("alpha beta gamma delta"), attrs, 140.0);
    assert!(
        shaped.lines.len() >= 2,
        "indented first line must wrap into multiple lines"
    );
    let first_x = shaped.lines[0].glyphs.first().unwrap().layout_x;
    let second_x = shaped.lines[1].glyphs.first().unwrap().layout_x;
    assert!((first_x - 40.0).abs() <= 0.1, "expected line 0 at 40px, got {first_x}");
    assert!(second_x.abs() <= 0.1, "expected line 1 at 0px, got {second_x}");
    let line0_right = shaped.lines[0]
        .glyphs
        .iter()
        .map(|g| g.layout_x + g.advance_width)
        .fold(0.0f32, f32::max);
    assert!(
        line0_right <= 140.1,
        "line 0 must fit within 140px, reached {line0_right}"
    );
}

#[test]
fn text_align_justify_expands_wrapped_lines_only_and_keeps_last_or_forced_break_unexpanded() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let attrs = TextAttributes {
        text_align: TextAlign::Justify,
        ..TextAttributes::default()
    };
    let shaped = shaper.shape(&mut fs, &verbatim("one two three four\nlast line"), attrs, 140.0);
    assert!(
        shaped.lines.len() >= 3,
        "expected wrapped + forced lines, got {}",
        shaped.lines.len()
    );
    let wrapped_right = shaped.lines[0]
        .glyphs
        .iter()
        .map(|g| g.layout_x + g.advance_width)
        .fold(0.0f32, f32::max);
    assert!(
        (wrapped_right - 140.0).abs() <= 0.5,
        "wrapped non-last line should justify to 140px, got {wrapped_right}"
    );
    let forced_line = shaped.lines.iter().find(|l| l.source_line == 1).unwrap();
    let forced_right = forced_line
        .glyphs
        .iter()
        .map(|g| g.layout_x + g.advance_width)
        .fold(0.0f32, f32::max);
    assert!(
        forced_right < 130.0,
        "forced-break / last paragraph line must not justify: {forced_right}"
    );
}

#[test]
fn text_underline_offset_shifts_underline_top_from_baseline() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let attrs = TextAttributes {
        text_underline_offset: Some(6.0),
        ..TextAttributes::default()
    };
    let shaped = shaper.shape(&mut fs, &verbatim("underline"), attrs, 300.0);
    let line = &shaped.lines[0];
    let run = &line.decorations[0];
    assert!(
        ((run.underline_top - line.y) - 6.0).abs() <= 0.01,
        "expected underline 6px below baseline ({}), got {}",
        line.y + 6.0,
        run.underline_top
    );
}

#[test]
fn unicode_bidi_override_reorders_latin_without_leaking_synthetic_glyphs() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let attrs = TextAttributes {
        direction: Direction::Rtl,
        unicode_bidi: UnicodeBidi::BidiOverride,
        ..TextAttributes::default()
    };
    let text = "abc";
    let shaped = shaper.shape(&mut fs, &verbatim(text), attrs, 300.0);
    let line = &shaped.lines[0];
    assert_eq!(line.glyphs.len(), 3, "synthetic bidi controls must emit no glyphs");
    let order: Vec<usize> = line.glyphs.iter().map(|g| g.source_start).collect();
    assert_eq!(order, [2, 1, 0], "bidi-override rtl must reverse visual order");
}

#[test]
fn rich_spans_honor_per_span_nowrap_break_all_and_bidi_isolate() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let prepared = prepare_inline_fragments(
        &[
            InlineFragment {
                text: "keep together ",
                white_space: WhiteSpace::Nowrap,
                text_transform: acacia_ui_style::TextTransform::None,
                language: None,
            },
            InlineFragment::normal("abcdefghij"),
        ],
        InlinePreparation::default(),
    );
    let spans = [
        RichSpan {
            span: ShapingSpan {
                text: &prepared[0],
                family: None,
                font_size: 16.0,
                line_height: 20.0,
                weight: 400,
                style: FontStyle::Normal,
                letter_spacing: 0.0,
                word_spacing: 0.0,
                metadata: 1,
            },
            white_space: WhiteSpace::Nowrap,
            word_break: WordBreak::Normal,
            overflow_wrap: OverflowWrap::Normal,
            direction: Direction::Ltr,
            unicode_bidi: UnicodeBidi::Isolate,
            underline_offset: Some(4.0),
            bidi_level: None,
        },
        RichSpan {
            span: ShapingSpan {
                text: &prepared[1],
                family: None,
                font_size: 16.0,
                line_height: 20.0,
                weight: 400,
                style: FontStyle::Normal,
                letter_spacing: 0.0,
                word_spacing: 0.0,
                metadata: 2,
            },
            white_space: WhiteSpace::Normal,
            word_break: WordBreak::BreakAll,
            overflow_wrap: OverflowWrap::Normal,
            direction: Direction::Ltr,
            unicode_bidi: UnicodeBidi::Normal,
            underline_offset: None,
            bidi_level: None,
        },
    ];
    let shaped = shaper.shape_rich_styled(
        &mut fs,
        &spans,
        RichShapingOptions {
            breaks: BreakPolicy::default(),
            direction: Direction::Ltr,
            overflow: LineOverflow::Clip,
            text_align: TextAlign::Left,
            text_indent: 0.0,
        },
        160.0,
    );
    assert!(
        shaped.lines.len() >= 2,
        "nowrap + break-all spans should split onto >=2 lines"
    );
    assert!(
        shaped.lines[0].glyphs.iter().filter(|g| g.metadata == 1).count() == "keep together ".len(),
        "nowrap span must stay unbroken on line 0"
    );
    let dec0 = shaped.lines[0].decorations.iter().find(|d| d.metadata == 1).unwrap();
    assert!(((dec0.underline_top - shaped.lines[0].y) - 4.0).abs() <= 0.01);
}

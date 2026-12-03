//! Where the rules of a decoration sit, which the font decides, and how far
//! each of them runs.

use super::*;
use crate::line_break::LineBreaks;

fn nowrap() -> BreakPolicy {
    BreakPolicy {
        breaks: LineBreaks::None,
        keep_all: false,
    }
}

fn shape_plain(fs: &mut FontSystem, text: &str, font_size: f32) -> ShapedText {
    let mut shaper = TextShaper::new(fs, font_size, font_size * 1.25);
    shaper.shape(fs, &verbatim(text), TextAttributes::default(), 500.0)
}

#[test]
fn every_shaped_line_carries_the_rules_its_font_states() {
    let mut fs = FontSystem::new();
    let shaped = shape_plain(&mut fs, "decorated", 16.0);

    let line = &shaped.lines[0];
    let [run] = line.decorations.as_slice() else {
        panic!("one font and one span make one run");
    };
    assert!(
        run.underline_top > line.y,
        "the underline goes under the baseline at {}, baseline {}",
        run.underline_top,
        line.y
    );
    assert!(
        run.overline_top < line.y,
        "the overline goes at the ascender, above the baseline"
    );
    assert!(
        run.line_through_top < line.y && run.line_through_top > run.overline_top,
        "the line-through goes through the text, between the ascender and the baseline"
    );
    assert!(run.underline_thickness > 0.0 && run.line_through_thickness > 0.0);
}

/// The rules come from the font, so they scale with the text rather than with
/// the line box.
#[test]
fn the_rules_scale_with_the_font_size() {
    let mut fs = FontSystem::new();
    let small = shape_plain(&mut fs, "decorated", 16.0);
    let large = shape_plain(&mut fs, "decorated", 32.0);

    let drop_under_baseline = |shaped: &ShapedText| {
        let line = &shaped.lines[0];
        line.decorations[0].underline_top - line.y
    };
    let small_drop = drop_under_baseline(&small);
    let large_drop = drop_under_baseline(&large);
    assert!(
        (large_drop - 2.0 * small_drop).abs() <= 0.01,
        "double the size should double the drop under the baseline, {small_drop} to {large_drop}"
    );
    let small = small.lines[0].decorations[0];
    let large = large.lines[0].decorations[0];
    assert!(
        (large.underline_thickness - 2.0 * small.underline_thickness).abs() <= 0.01,
        "double the size should double the thickness"
    );
}

/// A rule runs as far as the font it decorates, so a line of two spans carries
/// one run each and they meet without a gap.
#[test]
fn a_rich_line_carries_one_run_per_span() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let head = verbatim("head");
    let tail = verbatim("tail");
    fn span(text: &PreparedText, metadata: usize, font_size: f32) -> ShapingSpan<'_> {
        ShapingSpan {
            text,
            family: None,
            font_size,
            line_height: 20.0,
            weight: 400,
            style: FontStyle::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            metadata,
        }
    }
    let spans = [span(&head, 3, 16.0), span(&tail, 5, 24.0)];

    let shaped = shaper.shape_rich(&mut fs, &spans, nowrap(), Direction::Auto, LineOverflow::Clip, 500.0);
    let runs = &shaped.lines[0].decorations;
    assert_eq!(
        runs.iter().map(|run| run.metadata).collect::<Vec<_>>(),
        [3, 5],
        "each span decorates itself"
    );
    assert!(
        runs[1].underline_thickness > runs[0].underline_thickness,
        "the larger span draws the thicker rule"
    );
    assert!(
        (runs[0].x + runs[0].width - runs[1].x).abs() <= 0.01,
        "the runs should meet where the spans meet"
    );
}

/// A cut line is decorated as it ends up, not as it shaped: a rule that ran
/// over elided text would mark text nobody can read.
#[test]
fn a_cut_line_decorates_only_what_it_kept() {
    let mut fs = FontSystem::new();
    let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);
    let attributes = TextAttributes {
        breaks: nowrap(),
        overflow: LineOverflow::Ellipsis { width: 60.0 },
        ..TextAttributes::default()
    };
    let shaped = shaper.shape(&mut fs, &verbatim("aaaaaaaaaaaaaaaaaaaa"), attributes, 500.0);

    let line = &shaped.lines[0];
    let [run] = line.decorations.as_slice() else {
        panic!("one font and one span make one run");
    };
    assert!(
        run.width <= 60.0 + 0.01,
        "the rule should stop with the cut line, at {}",
        run.width
    );
}

/// Each rule is as thick as its face says that rule is, scaled from the em to
/// the font size: the strikeout states a thickness of its own, which the
/// line-through takes rather than the underline's.
#[test]
fn each_rule_is_as_thick_as_its_face_states() {
    let mut fs = FontSystem::new();
    let shaped = shape_plain(&mut fs, "decorated", 16.0);
    let line = &shaped.lines[0];
    let glyph = line.glyphs[0];
    let run = line.decorations[0];

    let font = fs
        .inner_mut()
        .get_font(glyph.font_id, glyph.font_weight)
        .expect("the shaping face reads");
    let metrics = font.metrics();
    let em = f32::from(metrics.units_per_em);
    let underline = metrics.underline.expect("the face states an underline");
    let strikeout = metrics.strikeout.expect("the face states a strikeout");
    assert!(
        (run.underline_thickness - underline.thickness / em * 16.0).abs() <= 1e-4,
        "underline {} against the face's {}",
        run.underline_thickness,
        underline.thickness / em * 16.0
    );
    assert!(
        (run.line_through_thickness - strikeout.thickness / em * 16.0).abs() <= 1e-4,
        "line-through {} against the face's {}",
        run.line_through_thickness,
        strikeout.thickness / em * 16.0
    );
}

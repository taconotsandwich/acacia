use super::*;
use crate::shaped_text::{GlyphQuad, ShapedGlyph};
use cosmic_text::{CacheKeyFlags, fontdb};

/// A glyph whose cluster stands for `start..end` of the source text.
fn glyph(start: usize, end: usize, bidi_level: u8, x: f32, width: f32) -> ShapedGlyph {
    ShapedGlyph {
        glyph_id: 1,
        font_id: fontdb::ID::dummy(),
        font_size: 16.0,
        font_weight: fontdb::Weight::NORMAL,
        cache_key_flags: CacheKeyFlags::empty(),
        metadata: 0,
        source_start: start,
        source_end: end,
        bidi_level,
        layout_x: x,
        advance_width: width,
        x,
        y: 0.0,
        raster_offset: [0.0, 0.0],
        width,
        height: 20.0,
        uv_min: [0.0, 0.0],
        uv_max: [0.0, 0.0],
        sdf_px_range: 0.0,
        stroke: GlyphQuad::default(),
    }
}

fn line(glyphs: Vec<ShapedGlyph>, source_line: usize, top: f32, rtl: bool) -> ShapedLine {
    ShapedLine {
        glyphs,
        decorations: Vec::new(),
        source_line,
        rtl,
        top,
        y: top + 16.0,
        line_height: 20.0,
        ascent: 16.0,
        descent: 4.0,
    }
}

fn shape(lines: Vec<ShapedLine>) -> ShapedText {
    let width = lines
        .iter()
        .map(|line| {
            line.glyphs
                .iter()
                .map(|glyph| glyph.layout_x + glyph.advance_width)
                .fold(0.0_f32, f32::max)
        })
        .fold(0.0_f32, f32::max);
    let height = lines
        .iter()
        .map(|line| line.top + line.line_height)
        .fold(0.0_f32, f32::max);
    ShapedText {
        lines,
        width,
        height,
        stroke_width: 0.0,
        raster_mode: crate::GlyphRasterMode::Smooth,
        ranges: Vec::new(),
    }
}

/// "ab" on one line, ten pixels per cluster.
fn ltr_shape() -> ShapedText {
    shape(vec![line(
        vec![glyph(0, 1, 0, 0.0, 10.0), glyph(1, 2, 0, 10.0, 10.0)],
        0,
        0.0,
        false,
    )])
}

/// "ab cd" soft-wrapped after "ab ": one hard line, two visual lines.
fn wrapped_shape() -> ShapedText {
    shape(vec![
        line(
            vec![
                glyph(0, 1, 0, 0.0, 10.0),
                glyph(1, 2, 0, 10.0, 10.0),
                glyph(2, 3, 0, 20.0, 10.0),
            ],
            0,
            0.0,
            false,
        ),
        line(
            vec![glyph(3, 4, 0, 0.0, 10.0), glyph(4, 5, 0, 10.0, 10.0)],
            0,
            20.0,
            false,
        ),
    ])
}

#[test]
fn a_click_lands_on_the_nearest_cluster_edge() {
    let shaped = ltr_shape();
    assert_eq!(shaped.hit_test("ab", [1.0, 5.0]).offset, 0);
    assert_eq!(shaped.hit_test("ab", [6.0, 5.0]).offset, 1);
    assert_eq!(shaped.hit_test("ab", [14.0, 5.0]).offset, 1);
    assert_eq!(shaped.hit_test("ab", [19.0, 5.0]).offset, 2);
}

#[test]
fn a_click_past_the_end_of_a_line_clamps_to_its_last_edge() {
    let shaped = ltr_shape();
    assert_eq!(shaped.hit_test("ab", [900.0, 5.0]).offset, 2);
    assert_eq!(shaped.hit_test("ab", [-900.0, 5.0]).offset, 0);
}

#[test]
fn a_click_inside_a_ligature_splits_it_by_grapheme() {
    let shaped = shape(vec![line(vec![glyph(0, 2, 0, 0.0, 20.0)], 0, 0.0, false)]);
    assert_eq!(shaped.hit_test("fi", [2.0, 5.0]).offset, 0);
    assert_eq!(shaped.hit_test("fi", [11.0, 5.0]).offset, 1);
    assert_eq!(shaped.hit_test("fi", [18.0, 5.0]).offset, 2);
}

#[test]
fn a_click_in_right_to_left_text_reads_edges_in_visual_order() {
    // One RTL cluster per Hebrew letter, laid out right to left.
    let source = "אב";
    let first = "א".len();
    let shaped = shape(vec![line(
        vec![glyph(0, first, 1, 10.0, 10.0), glyph(first, source.len(), 1, 0.0, 10.0)],
        0,
        0.0,
        true,
    )]);
    // The logical start is the rightmost edge.
    assert_eq!(shaped.hit_test(source, [19.0, 5.0]).offset, 0);
    assert_eq!(shaped.hit_test(source, [11.0, 5.0]).offset, first);
    assert_eq!(shaped.hit_test(source, [1.0, 5.0]).offset, source.len());
}

#[test]
fn a_click_below_the_first_line_reads_the_line_it_landed_on() {
    let shaped = wrapped_shape();
    assert_eq!(shaped.hit_test("ab cd", [1.0, 5.0]).offset, 0);
    assert_eq!(shaped.hit_test("ab cd", [1.0, 25.0]).offset, 3);
    assert_eq!(shaped.hit_test("ab cd", [1.0, 900.0]).offset, 3);
    assert_eq!(shaped.hit_test("ab cd", [19.0, 900.0]).offset, 5);
}

#[test]
fn a_click_on_the_boundary_between_lines_lands_on_the_lower_line() {
    let shaped = wrapped_shape();
    assert_eq!(shaped.hit_test("ab cd", [1.0, 20.0]).offset, 3);
}

#[test]
fn a_click_past_a_wrapped_lines_end_stays_upstream_of_the_break() {
    let shaped = wrapped_shape();
    let upstream = shaped.hit_test("ab cd", [900.0, 5.0]);
    assert_eq!(upstream.offset, 3);
    assert_eq!(upstream.affinity, TextAffinity::Upstream);

    let downstream = shaped.hit_test("ab cd", [1.0, 25.0]);
    assert_eq!(downstream.offset, 3);
    assert_eq!(downstream.affinity, TextAffinity::Downstream);
}

#[test]
fn a_hard_line_break_needs_no_affinity() {
    let shaped = shape(vec![
        line(vec![glyph(0, 1, 0, 0.0, 10.0)], 0, 0.0, false),
        line(vec![glyph(2, 3, 0, 0.0, 10.0)], 1, 20.0, false),
    ]);
    assert_eq!(
        shaped.hit_test("a\nb", [900.0, 5.0]),
        TextHit {
            offset: 1,
            affinity: TextAffinity::Downstream,
        }
    );
}

#[test]
fn affinity_chooses_which_line_a_wrap_caret_paints_on() {
    let shaped = wrapped_shape();
    let upstream = shaped
        .caret_rect("ab cd", 3, TextAffinity::Upstream)
        .expect("caret on the line that broke");
    assert_eq!(upstream.top, 0.0);
    assert_eq!(upstream.x, 30.0);

    let downstream = shaped
        .caret_rect("ab cd", 3, TextAffinity::Downstream)
        .expect("caret on the line that continues");
    assert_eq!(downstream.top, 20.0);
    assert_eq!(downstream.x, 0.0);
}

#[test]
fn a_caret_outside_every_shaped_line_falls_back_to_the_nearest() {
    let shaped = ltr_shape();
    let rect = shaped
        .caret_rect("ab", 9, TextAffinity::Downstream)
        .expect("a shape with lines always answers");
    assert_eq!(rect.top, 0.0);
    assert!(shaped.caret_rect("ab", 0, TextAffinity::Downstream).is_some());
    assert_eq!(shape(Vec::new()).caret_rect("", 0, TextAffinity::Downstream), None);
}

#[test]
fn a_selection_covers_the_clusters_it_names() {
    let shaped = ltr_shape();
    let rects = shaped.selection_rects("ab", 0..2);
    assert_eq!(rects.len(), 1, "continuous text paints as one rectangle");
    assert_eq!(rects[0].x(), 0.0);
    assert_eq!(rects[0].width(), 20.0);
    assert_eq!(rects[0].y(), 0.0);
    assert_eq!(rects[0].height(), 20.0);
}

#[test]
fn an_empty_selection_paints_nothing() {
    assert!(ltr_shape().selection_rects("ab", 1..1).is_empty());
}

#[test]
fn a_selection_inside_one_cluster_covers_its_share_of_the_advance() {
    let shaped = shape(vec![line(vec![glyph(0, 2, 0, 0.0, 20.0)], 0, 0.0, false)]);
    let rects = shaped.selection_rects("fi", 0..1);
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].x(), 0.0);
    assert_eq!(rects[0].width(), 10.0);
}

#[test]
fn a_wrapped_selection_paints_one_rectangle_per_line() {
    let shaped = wrapped_shape();
    let rects = shaped.selection_rects("ab cd", 1..5);
    assert_eq!(rects.len(), 2);
    assert_eq!((rects[0].x(), rects[0].width(), rects[0].y()), (10.0, 20.0, 0.0));
    assert_eq!((rects[1].x(), rects[1].width(), rects[1].y()), (0.0, 20.0, 20.0));
}

#[test]
fn a_selection_across_a_direction_change_paints_each_visual_run() {
    // "a" then two RTL letters then "b": the RTL run is laid out backwards, so
    // selecting the whole line is still one continuous rectangle, while
    // selecting across the boundary is not.
    let hebrew = "אב";
    let first = "א".len();
    let source = format!("a{hebrew}b");
    let shaped = shape(vec![line(
        vec![
            glyph(0, 1, 0, 0.0, 10.0),
            glyph(1 + first, 1 + hebrew.len(), 1, 10.0, 10.0),
            glyph(1, 1 + first, 1, 20.0, 10.0),
            glyph(1 + hebrew.len(), source.len(), 0, 30.0, 10.0),
        ],
        0,
        0.0,
        false,
    )]);

    let whole = shaped.selection_rects(&source, 0..source.len());
    assert_eq!(whole.len(), 1);
    assert_eq!((whole[0].x(), whole[0].width()), (0.0, 40.0));

    let split = shaped.selection_rects(&source, 0..1 + first);
    assert_eq!(
        split.len(),
        2,
        "a logical range that is visually split paints one rectangle per run"
    );
    assert_eq!((split[0].x(), split[0].width()), (0.0, 10.0));
    assert_eq!((split[1].x(), split[1].width()), (20.0, 10.0));
}

#[test]
fn a_line_reports_the_source_it_covers() {
    let wrapped = wrapped_shape();
    assert_eq!(wrapped.lines[0].source_span(), Some(0..3));
    assert_eq!(wrapped.lines[1].source_span(), Some(3..5));
    assert_eq!(line(Vec::new(), 0, 0.0, false).source_span(), None);
}

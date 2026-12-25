use super::*;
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

fn line(glyphs: Vec<ShapedGlyph>, rtl: bool) -> ShapedLine {
    ShapedLine {
        glyphs,
        decorations: Vec::new(),
        source_line: 0,
        rtl,
        top: 0.0,
        y: 0.0,
        line_height: 20.0,
        ascent: 0.0,
        descent: 20.0,
    }
}

#[test]
fn caret_splits_ltr_ligature_by_grapheme() {
    let line = line(vec![glyph(0, 2, 0, 4.0, 20.0)], false);
    assert_eq!(line.caret_offset_x("fi", 0), 4.0);
    assert_eq!(line.caret_offset_x("fi", 1), 14.0);
    assert_eq!(line.caret_offset_x("fi", 2), 24.0);
}

#[test]
fn caret_reverses_edges_for_rtl_cluster() {
    let text = "אב";
    let line = line(vec![glyph(0, text.len(), 1, 10.0, 20.0)], true);
    assert_eq!(line.caret_offset_x(text, 0), 30.0);
    assert_eq!(line.caret_offset_x(text, "א".len()), 20.0);
    assert_eq!(line.caret_offset_x(text, text.len()), 10.0);
}

#[test]
fn caret_uses_layout_advance_after_raster_bounds_change() {
    let mut glyph = glyph(0, 1, 0, 5.0, 12.0);
    glyph.x = 2.0;
    glyph.width = 7.0;
    let line = line(vec![glyph], false);
    assert_eq!(line.caret_offset_x("a", 1), 17.0);
}

#[test]
fn caret_splits_a_collapsed_white_space_cluster_by_source_grapheme() {
    // "a   b" shapes as "a b": the space cluster stands for three source
    // bytes, so carets inside the authored run spread across its advance.
    let source = "a   b";
    let line = line(
        vec![
            glyph(0, 1, 0, 0.0, 10.0),
            glyph(1, 4, 0, 10.0, 30.0),
            glyph(4, 5, 0, 40.0, 10.0),
        ],
        false,
    );
    assert_eq!(line.caret_offset_x(source, 1), 10.0);
    assert_eq!(line.caret_offset_x(source, 2), 20.0);
    assert_eq!(line.caret_offset_x(source, 3), 30.0);
    assert_eq!(line.caret_offset_x(source, 4), 40.0);
    assert_eq!(line.caret_offset_x(source, 5), 50.0);
}

#[test]
fn pixel_glyph_quad_position_snaps_fractional_baseline_and_preserves_equal_native_gaps() {
    let mut first = glyph(0, 1, 0, 0.0, 5.0);
    first.y = 7.8;
    first.raster_offset = [1.0, -7.0];
    let mut second = glyph(1, 2, 0, 6.0, 5.0);
    second.y = 7.8;
    second.raster_offset = [1.0, -7.0];
    let mut third = glyph(2, 3, 0, 12.0, 5.0);
    third.y = 8.8;
    third.raster_offset = [1.0, -6.0];

    let mut shaped_line = line(vec![first, second, third], false);
    shaped_line.y = 7.8;

    let p0 = shaped_line.glyph_quad_position(&shaped_line.glyphs[0], GlyphRasterMode::Pixel);
    let p1 = shaped_line.glyph_quad_position(&shaped_line.glyphs[1], GlyphRasterMode::Pixel);
    let p2 = shaped_line.glyph_quad_position(&shaped_line.glyphs[2], GlyphRasterMode::Pixel);
    assert_eq!(p0, [1.0, 1.0]);
    assert_eq!(p1, [7.0, 1.0]);
    assert_eq!(p2, [13.0, 3.0]);
    assert_eq!(p1[0] - (p0[0] + first.width), p2[0] - (p1[0] + second.width));

    for mode in [GlyphRasterMode::Smooth, GlyphRasterMode::Sdf] {
        assert_eq!(
            shaped_line.glyph_quad_position(&shaped_line.glyphs[0], mode),
            [1.0, 0.8000002]
        );
        assert_eq!(
            shaped_line.glyph_quad_position(&shaped_line.glyphs[1], mode),
            [7.0, 0.8000002]
        );
    }
}

#[test]
fn centered_origin_pixels_rounds_half_extents_only_in_pixel_mode() {
    assert_eq!(
        centered_origin_pixels([25.0, 9.6], GlyphRasterMode::Pixel),
        [-12.0, 4.0]
    );
    assert_eq!(
        centered_origin_pixels([24.0, 8.0], GlyphRasterMode::Pixel),
        [-12.0, 4.0]
    );
    assert_eq!(centered_origin_pixels([0.0, -3.0], GlyphRasterMode::Pixel), [-0.0, 0.0]);
    assert_eq!(
        centered_origin_pixels([25.0, 9.6], GlyphRasterMode::Smooth),
        [-12.5, 4.8]
    );
    assert_eq!(centered_origin_pixels([25.0, 9.6], GlyphRasterMode::Sdf), [-12.5, 4.8]);
}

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

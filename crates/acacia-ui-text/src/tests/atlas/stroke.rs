//! A stroked glyph: its own atlas entry, rasterized as the band a pen draws
//! along the outline rather than as the filled shape.

use super::*;

#[test]
fn a_stroke_is_its_own_entry_and_a_zero_stroke_is_the_fill() {
    let fill = upright(cosmic_text::fontdb::ID::dummy(), 42, 16.0, 2.0);
    let stroked = fill.stroked(3.0);
    assert_ne!(
        fill, stroked,
        "a stroke is a different bitmap from the fill"
    );
    assert_eq!(stroked.stroke_width(), 3.0);
    assert_eq!(fill.stroke_width(), 0.0);
    assert_eq!(fill.stroked(0.0), fill, "a zero-width pen is no stroke");
    assert_ne!(
        stroked,
        fill.stroked(3.5),
        "each pen width keeps its own entry"
    );
}

/// The pen is centred on the outline, so the stroke bitmap reaches half the
/// pen width past the fill on every side, and the middle of a thick stem --
/// solid in the fill -- is left empty by a pen narrower than the stem.
#[cfg(feature = "embedded-font")]
#[test]
fn a_stroke_rasterizes_the_band_along_the_outline() {
    let mut font_system = FontSystem::new();
    let mut atlas = GlyphAtlas::new();
    let glyph = shape_glyphs(&mut font_system, "l", 96.0, 110.0)
        .into_iter()
        .next()
        .expect("the embedded font shapes `l`");
    let (fill_key, cache_key) = glyph.raster_keys(1.0);
    let fill = atlas
        .get_or_insert(&mut font_system, fill_key, cache_key)
        .expect("fill raster");
    let stroke = atlas
        .get_or_insert(&mut font_system, fill_key.stroked(2.0), cache_key)
        .expect("stroke raster");
    assert_eq!(atlas.glyph_count(), 2);
    assert_eq!(stroke.fallback, None);

    assert!(
        stroke.width > fill.width && stroke.height > fill.height,
        "the stroke reaches past the fill: {}x{} against {}x{}",
        stroke.width,
        stroke.height,
        fill.width,
        fill.height
    );
    assert!(stroke.left < fill.left && stroke.top > fill.top);

    let fill_pixels = read_region(&atlas, fill);
    let stroke_pixels = read_region(&atlas, stroke);
    let (row, column) = (fill.height as i32 / 2, fill.width as i32 / 2);
    assert_eq!(
        fill_pixels[(row * fill.width as i32 + column) as usize],
        u8::MAX,
        "the middle of the stem is solid in the fill"
    );
    // The same point of the glyph, in the stroke bitmap's own coordinates.
    let stroke_row = row + (stroke.top - fill.top);
    let stroke_column = column + (fill.left - stroke.left);
    assert_eq!(
        stroke_pixels[(stroke_row * stroke.width as i32 + stroke_column) as usize],
        0,
        "a 2px pen leaves the middle of a {}px stem empty",
        fill.width
    );
    assert!(
        stroke_pixels.contains(&u8::MAX),
        "the band along the outline is solid"
    );
}

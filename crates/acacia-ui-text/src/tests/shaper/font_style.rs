use super::*;

/// Shape `text` under an authored slant.
fn shape_slanted(fs: &mut FontSystem, text: &str, style: FontStyle) -> ShapedText {
    let mut shaper = TextShaper::new(fs, 16.0, 20.0);
    let attributes = TextAttributes {
        style,
        ..TextAttributes::default()
    };
    shaper.shape(fs, &verbatim(text), attributes, 500.0)
}

/// The rasterizer flags of every glyph on the first line.
fn flags(shaped: &ShapedText) -> Vec<cosmic_text::CacheKeyFlags> {
    shaped.lines[0]
        .glyphs
        .iter()
        .map(|glyph| glyph.cache_key_flags)
        .collect()
}

/// The embedded family ships one upright face, so a slanted request reaches
/// the shaper as a font attribute no face answers and comes back marked for
/// synthesis. An upright request is drawn as the face was designed.
#[test]
fn a_slant_no_face_is_drawn_in_is_marked_for_synthesis() {
    let mut fs = FontSystem::new();

    for style in [FontStyle::Italic, FontStyle::Oblique] {
        let shaped = shape_slanted(&mut fs, "abc", style);
        assert!(
            flags(&shaped)
                .iter()
                .all(|flags| flags.contains(cosmic_text::CacheKeyFlags::FAKE_ITALIC)),
            "{style:?} should be synthesized"
        );
    }

    let upright = shape_slanted(&mut fs, "abc", FontStyle::Normal);
    assert!(
        flags(&upright)
            .iter()
            .all(|flags| !flags.contains(cosmic_text::CacheKeyFlags::FAKE_ITALIC))
    );
}

/// A synthesized slant is a different bitmap of the same glyph at the same
/// size, so it must not be served the upright glyph's atlas entry.
#[test]
fn upright_and_synthesized_glyphs_of_one_face_key_apart() {
    let mut fs = FontSystem::new();

    let upright = shape_slanted(&mut fs, "a", FontStyle::Normal);
    let italic = shape_slanted(&mut fs, "a", FontStyle::Italic);
    let upright = upright.lines[0].glyphs[0].raster_keys(1.0).0;
    let italic = italic.lines[0].glyphs[0].raster_keys(1.0).0;

    assert_eq!(upright.font_id, italic.font_id);
    assert_eq!(upright.glyph_id, italic.glyph_id);
    assert_eq!(upright.raster_size_tenths, italic.raster_size_tenths);
    assert_ne!(upright, italic);
}

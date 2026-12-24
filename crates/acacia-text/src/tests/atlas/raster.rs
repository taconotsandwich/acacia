use super::*;
#[test]
fn regular_masks_match_the_upstream_rasterizer_at_sizes_slants_and_subpixel_offsets() {
    let mut fonts = FontSystem::new();
    let mut upstream = cosmic_text::SwashCache::new();
    let mut context = ScaleContext::new();
    for size in [11.0, 16.0, 48.0] {
        let mut shaper = crate::TextShaper::new(&mut fonts, size, size * 1.25);
        let shaped = shaper.shape(
            &mut fonts,
            &crate::PreparedText::verbatim("iHmWo"),
            crate::TextAttributes::default(),
            f32::INFINITY,
        );
        for flags in [
            CacheKeyFlags::empty(),
            CacheKeyFlags::FAKE_ITALIC,
            CacheKeyFlags::DISABLE_HINTING,
            CacheKeyFlags::PIXEL_FONT,
        ] {
            for offset in [0.0, 0.25] {
                for glyph in &shaped.lines[0].glyphs {
                    let (key, _, _) = CacheKey::new(
                        glyph.font_id,
                        glyph.glyph_id,
                        size,
                        (offset, 0.0),
                        glyph.font_weight,
                        flags,
                    );
                    let expected = upstream.get_image_uncached(fonts.inner_mut(), key).unwrap();
                    let actual =
                        render_glyph(fonts.inner_mut(), &mut context, key, 0.0, GlyphRasterMode::Smooth, None).unwrap();
                    assert_eq!(
                        (actual.left, actual.top, actual.width, actual.height),
                        (
                            expected.placement.left,
                            expected.placement.top,
                            expected.placement.width,
                            expected.placement.height,
                        )
                    );
                    assert_eq!(actual.sdf_px_range, 0.0);
                    assert_eq!(expected.content, cosmic_text::SwashContent::Mask);
                    assert_eq!(
                        actual.data, expected.data,
                        "size={size}, flags={flags:?}, offset={offset}, glyph={}",
                        glyph.glyph_id
                    );
                }
            }
        }
    }
}

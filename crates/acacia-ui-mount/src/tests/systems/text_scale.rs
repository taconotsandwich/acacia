

#[test]
fn retina_window_rasterizes_glyphs_at_the_physical_size_and_paints_logical_quads() {
    // The same 400x200 logical canvas, once on a 1x display and once on a 2x.
    let (unscaled_world, unscaled) = input_canvas_scaled(SCALED_TEXT_DOC, 400, 200, 1.0);
    let (retina_world, retina) = input_canvas_scaled(SCALED_TEXT_DOC, 800, 400, 2.0);
    let unscaled_text = scaled_text_node(&unscaled_world, unscaled);
    let retina_text = scaled_text_node(&retina_world, retina);

    let unscaled_glyphs = shaped_glyphs(&unscaled_world, unscaled, unscaled_text);
    let retina_glyphs = shaped_glyphs(&retina_world, retina, retina_text);
    assert!(
        !unscaled_glyphs.is_empty(),
        "the fixture must shape glyphs for this test to mean anything"
    );
    assert_eq!(
        unscaled_glyphs.len(),
        retina_glyphs.len(),
        "the display scale must not change how text shapes"
    );
    assert_eq!(
        shaped_line_heights(&unscaled_world, unscaled, unscaled_text),
        shaped_line_heights(&retina_world, retina, retina_text),
        "line heights are authored logical pixels"
    );

    let mut rasters_grew = false;
    for (index, (logical, physical)) in unscaled_glyphs.iter().zip(&retina_glyphs).enumerate() {
        assert_eq!(
            logical.advance_width, physical.advance_width,
            "glyph {index} advance must stay logical"
        );
        assert_eq!(
            (logical.layout_x, logical.x),
            (physical.layout_x, physical.x),
            "glyph {index} keeps its logical layout position and pen"
        );
        // The 16px label's 16.32px ascent and 4.8px descent go to 16 and 5
        // on 1x pixels and to 16.5 and 5 on 2x ones, so the baseline of its
        // 20px line lies 15.5 and 15.75 below the line's top.
        assert_eq!(
            [logical.y, physical.y],
            [15.5, 15.75],
            "glyph {index} sits on its line's baseline on each display's pixels"
        );
        assert!(
            (logical.width - physical.width).abs() <= 1.0
                && (logical.height - physical.height).abs() <= 1.0,
            "glyph {index} paints the same logical quad, got {}x{} against {}x{}",
            physical.width,
            physical.height,
            logical.width,
            logical.height
        );

        let Some(logical_region) = atlas_region(&unscaled_world, logical, 1.0) else {
            continue;
        };
        let Some(physical_region) = atlas_region(&retina_world, physical, 2.0) else {
            continue;
        };
        if logical_region.width == 0 || logical_region.height == 0 {
            continue;
        }
        let twice = |edge: u16| (u32::from(edge) * 2).saturating_sub(1);
        assert!(
            u32::from(physical_region.width) >= twice(logical_region.width)
                && u32::from(physical_region.height) >= twice(logical_region.height),
            "glyph {index} must be rasterized at twice the pixels on a 2x display, \
             got {}x{} against {}x{}",
            physical_region.width,
            physical_region.height,
            logical_region.width,
            logical_region.height
        );
        rasters_grew = true;

        let (logical_key, _) = physical.raster_keys(1.0);
        assert!(
            retina_world
                .resource::<GlyphAtlas>()
                .lookup(&logical_key)
                .is_none(),
            "a 2x window must never rasterize glyph {index} at the logical size"
        );
    }
    assert!(
        rasters_grew,
        "at least one glyph must have a bitmap in both atlases"
    );
}

#[test]
fn text_rendering_selects_sdf_for_geometric_precision_and_world_space() {
    crate::test_support::systems::text_rendering_selects_sdf_for_geometric_precision_and_world_space();
}

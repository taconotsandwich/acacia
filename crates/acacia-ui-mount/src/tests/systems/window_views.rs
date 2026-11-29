

#[test]
fn each_window_rasterizes_its_own_glyphs_for_its_own_display() {
    let mut world = two_display_world();
    let on_primary = mount_text_canvas(&mut world, PRIMARY_WINDOW_ID);
    let on_second = mount_text_canvas(&mut world, SECOND_WINDOW);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);

    assert_eq!(canvas(&world, on_primary).atlas_scale, 1.0);
    assert_eq!(
        canvas(&world, on_second).atlas_scale,
        2.0,
        "a canvas on a 2x window rasterizes at 2x, whatever display the first window is on"
    );

    let text = scaled_text_node(&world, on_second);
    let glyphs = shaped_glyphs(&world, on_second, text);
    assert!(
        !glyphs.is_empty(),
        "the fixture must shape glyphs for this test to mean anything"
    );
    for (index, glyph) in glyphs.iter().enumerate() {
        assert!(
            atlas_region(&world, glyph, 2.0).is_some(),
            "glyph {index} of the second window needs a bitmap at that window's physical size"
        );
    }

    // Authored layout is logical, so the two canvases lay out the same text the
    // same way however far apart their displays are.
    let primary_text = scaled_text_node(&world, on_primary);
    assert_eq!(
        shaped_glyphs(&world, on_primary, primary_text)
            .iter()
            .map(|glyph| glyph.advance_width)
            .collect::<Vec<_>>(),
        glyphs
            .iter()
            .map(|glyph| glyph.advance_width)
            .collect::<Vec<_>>(),
        "display scale reaches the atlas and the paint, never the authored layout"
    );
}

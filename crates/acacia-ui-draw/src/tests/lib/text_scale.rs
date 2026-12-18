// -----------------------------------------------------------------------
// Display-scale correct glyph rasterization.
//
// Shaping, layout, and the painted quads are logical: an authored 16px label
// covers the same box whatever display its window is on. Glyph bitmaps are
// not. On a 2x window they are rasterized at 32 physical pixels, so the atlas
// key carries the physical size and the atlas metrics are divided by the scale
// again on the way back into logical paint coordinates. Rasterizing at the
// logical size instead is the blurry-text defect: 1x bitmaps stretched over
// twice as many pixels.
// -----------------------------------------------------------------------

/// Painted glyph quads of `node`, as position/size/UV tuples. `UITextInstance`
/// is a GPU record without equality, so compare the geometry that matters.
fn painted_quads(world: &World, entity: acacia_core::Entity, node: u32) -> Vec<[f32; 8]> {
    canvas(world, entity)
        .geometry_cache
        .get(node)
        .map(|geometry| {
            geometry
                .text
                .iter()
                .map(|quad| {
                    [
                        quad.position[0],
                        quad.position[1],
                        quad.size[0],
                        quad.size[1],
                        quad.uv_min[0],
                        quad.uv_min[1],
                        quad.uv_max[0],
                        quad.uv_max[1],
                    ]
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Move the window to a display of `scale_factor`, keeping the logical canvas
/// size fixed so nothing but the scale changes.
fn move_window_to_scale(world: &mut World, width: u32, height: u32, scale_factor: f64) {
    let window = world.resource_mut::<WindowState>();
    window.width = width;
    window.height = height;
    window.scale_factor = scale_factor;
}

/// The part of a UI frame that reacts to a display-scale change: no styling,
/// only the layout that builds lines on the new device pixels, atlas
/// placement and paint.
fn rasterize_and_paint(world: &mut World) {
    ui_frame_context_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_paint_system(world);
}

/// A window that moves to a 2x display lays its text out again, as its line
/// is built on whole device pixels: the 16px label's 16.32px ascent and 4.8px
/// descent go to 16 and 5 at 1x and to 16.5 and 5 at 2x, so in its 20px line
/// the baseline moves from 15.5 to 15.75 below the line's top. The label
/// keeps its box and its logical advances, and its glyphs repaint from
/// bitmaps at the new physical size.
#[test]
fn display_scale_change_lays_text_out_again_and_repaints_its_glyphs() {
    let (mut world, entity) = input_canvas_scaled(SCALED_TEXT_DOC, 400, 200, 1.0);
    ui_paint_system(&mut world);
    let text = scaled_text_node(&world, entity);

    let advances: Vec<f32> = shaped_glyphs(&world, entity, text)
        .iter()
        .map(|glyph| glyph.advance_width)
        .collect();
    let line_heights = shaped_line_heights(&world, entity, text);
    let baselines = |world: &World| -> Vec<f32> {
        shaped_glyphs(world, entity, text)
            .iter()
            .map(|glyph| glyph.y)
            .collect()
    };
    assert_eq!(baselines(&world), [15.5; 2], "at 1x");
    let (layout_size, text_rect) = {
        let state = canvas(&world, entity);
        assert!(
            !state
                .view()
                .live_node(text)
                .unwrap()
                .state()
                .dirty
                .intersects(DirtyFlags::PAINT_DIRTY),
            "paint settles the text node before the scale changes"
        );
        let rect = state.layout_rect(text).expect("laid out text");
        (state.last_layout_size, [rect.x, rect.y, rect.width, rect.height])
    };

    // The window moves to a 2x display: same logical canvas, twice the pixels.
    move_window_to_scale(&mut world, 800, 400, 2.0);
    ui_frame_context_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);

    let state = canvas(&world, entity);
    assert!(
        state
            .view()
            .live_node(text)
            .unwrap()
            .state()
            .dirty
            .intersects(DirtyFlags::PAINT_DIRTY),
        "a scale change invalidates the rasterized placement, so text repaints"
    );
    assert_eq!(
        state.last_layout_size, layout_size,
        "the logical canvas size is unchanged"
    );
    let rect = state.layout_rect(text).expect("laid out text");
    assert_eq!(
        [rect.x, rect.y, rect.width, rect.height],
        text_rect,
        "the text keeps its laid-out box across the scale change"
    );
    assert_eq!(state.atlas_scale, 2.0);
    drop(state);

    assert_eq!(baselines(&world), [15.75; 2], "at 2x");
    let glyphs = shaped_glyphs(&world, entity, text);
    assert_eq!(
        glyphs
            .iter()
            .map(|glyph| glyph.advance_width)
            .collect::<Vec<_>>(),
        advances,
        "shaped advances stay logical across the scale change"
    );
    assert_eq!(shaped_line_heights(&world, entity, text), line_heights);
    for (index, glyph) in glyphs.iter().enumerate() {
        assert!(
            atlas_region(&world, glyph, 2.0).is_some(),
            "glyph {index} must have a bitmap at the new physical size"
        );
    }
}

#[test]
fn moving_between_displays_reuses_the_bitmaps_it_already_rasterized() {
    let (mut world, entity) = input_canvas_scaled(SCALED_TEXT_DOC, 400, 200, 1.0);
    ui_paint_system(&mut world);
    let text = scaled_text_node(&world, entity);
    let unscaled_quads = painted_quads(&world, entity, text);
    assert!(
        !unscaled_quads.is_empty(),
        "the fixture must paint glyphs for this test to mean anything"
    );
    let unscaled_entries = world.resource::<GlyphAtlas>().glyph_count();

    move_window_to_scale(&mut world, 800, 400, 2.0);
    rasterize_and_paint(&mut world);
    let retina_quads = painted_quads(&world, entity, text);
    let retina_entries = world.resource::<GlyphAtlas>().glyph_count();
    assert!(
        retina_entries > unscaled_entries,
        "the 2x pass rasterizes bitmaps at a physical size the atlas did not hold"
    );
    assert_eq!(
        retina_quads.len(),
        unscaled_quads.len(),
        "the same glyphs paint on both displays"
    );

    move_window_to_scale(&mut world, 400, 200, 1.0);
    rasterize_and_paint(&mut world);
    assert_eq!(
        world.resource::<GlyphAtlas>().glyph_count(),
        retina_entries,
        "returning to 1x reuses the bitmaps it rasterized the first time"
    );
    assert_eq!(
        painted_quads(&world, entity, text),
        unscaled_quads,
        "and paints exactly the quads it painted at that scale before"
    );
}

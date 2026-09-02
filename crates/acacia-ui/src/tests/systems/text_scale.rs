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

const SCALED_TEXT_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#label { display: flex; color: #ffffff; font-size: 16px; line-height: 20px; }
</style></head><body><div id="label">Ag</div></body></html>"#;

/// DOM index of the text child under `#label`, which is where its shape lives.
fn scaled_text_node(world: &World, entity: acacia_core::Entity) -> u32 {
    let label = node_index(world, entity, "#label");
    canvas(world, entity)
        .dom
        .direct_text_nodes(label)
        .next()
        .expect("#label should carry a text child")
}

fn shaped_glyphs(
    world: &World,
    entity: acacia_core::Entity,
    node: u32,
) -> Vec<acacia_ui_text::ShapedGlyph> {
    canvas(world, entity)
        .shaped_text
        .get(&node)
        .map(|shape| {
            shape
                .lines
                .iter()
                .flat_map(|line| line.glyphs.iter().copied())
                .collect()
        })
        .unwrap_or_default()
}

fn shaped_line_heights(world: &World, entity: acacia_core::Entity, node: u32) -> Vec<f32> {
    canvas(world, entity)
        .shaped_text
        .get(&node)
        .map(|shape| shape.lines.iter().map(|line| line.line_height).collect())
        .unwrap_or_default()
}

/// Painted glyph quads of `node`, as position/size/UV tuples. `UiTextInstance`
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

fn atlas_region(
    world: &World,
    glyph: &acacia_ui_text::ShapedGlyph,
    target_scale: f32,
) -> Option<acacia_ui_text::AtlasRegion> {
    let (key, _) = glyph.raster_keys(target_scale);
    world.resource::<GlyphAtlas>().lookup(&key).copied()
}

/// Move the window to a display of `scale_factor`, keeping the logical canvas
/// size fixed so nothing but the scale changes.
fn move_window_to_scale(world: &mut World, width: u32, height: u32, scale_factor: f64) {
    let window = world.resource_mut::<WindowState>();
    window.width = width;
    window.height = height;
    window.scale_factor = scale_factor;
}

/// The part of a UI frame that reacts to a display-scale change: no styling and
/// no layout, only atlas placement and paint.
fn rasterize_and_paint(world: &mut World) {
    ui_frame_context_system(world);
    ui_text_shaping_system(world);
    ui_paint_system(world);
}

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
            (logical.layout_x, logical.x, logical.y),
            (physical.layout_x, physical.x, physical.y),
            "glyph {index} keeps its logical layout position and pen"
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
fn display_scale_change_repaints_glyphs_without_invalidating_layout() {
    let (mut world, entity) = input_canvas_scaled(SCALED_TEXT_DOC, 400, 200, 1.0);
    ui_paint_system(&mut world);
    let text = scaled_text_node(&world, entity);

    let advances: Vec<f32> = shaped_glyphs(&world, entity, text)
        .iter()
        .map(|glyph| glyph.advance_width)
        .collect();
    let line_heights = shaped_line_heights(&world, entity, text);
    let (layout_size, text_rect, shape_key) = {
        let state = canvas(&world, entity);
        assert!(
            !state
                .dom
                .node(text)
                .dirty
                .intersects(DirtyFlags::PAINT_DIRTY),
            "paint settles the text node before the scale changes"
        );
        let rect = state.layout_rect(text).expect("laid out text");
        (
            state.last_layout_size,
            [rect.x, rect.y, rect.width, rect.height],
            state.shaped_text_keys.get(&text).cloned(),
        )
    };

    // The window moves to a 2x display: same logical canvas, twice the pixels.
    move_window_to_scale(&mut world, 800, 400, 2.0);
    ui_frame_context_system(&mut world);
    ui_text_shaping_system(&mut world);

    let state = canvas(&world, entity);
    let dirty = state.dom.node(text).dirty;
    assert!(
        dirty.intersects(DirtyFlags::PAINT_DIRTY),
        "a scale change invalidates the rasterized placement, so text repaints"
    );
    assert!(
        !dirty.intersects(DirtyFlags::LAYOUT_DIRTY),
        "authored layout is logical and a scale change must not dirty it"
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
    assert_eq!(
        state.shaped_text_keys.get(&text).cloned(),
        shape_key,
        "the text is not reshaped, only re-rasterized"
    );
    assert_eq!(state.atlas_scale, 2.0);
    drop(state);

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

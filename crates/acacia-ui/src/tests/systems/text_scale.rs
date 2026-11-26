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

pub(super) const SCALED_TEXT_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#label { display: flex; color: #ffffff; font-size: 16px; line-height: 20px; }
</style></head><body><div id="label">Ag</div></body></html>"#;

/// DOM index of the text child under `#label`, which is where its shape lives.
pub(super) fn scaled_text_node(world: &World, entity: acacia_core::Entity) -> u32 {
    let label = node_index(world, entity, "#label");
    canvas(world, entity).dom()
        .direct_text_nodes(label)
        .next()
        .expect("#label should carry a text child")
}

pub(super) fn shaped_glyphs(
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

pub(super) fn shaped_line_heights(world: &World, entity: acacia_core::Entity, node: u32) -> Vec<f32> {
    canvas(world, entity)
        .shaped_text
        .get(&node)
        .map(|shape| shape.lines.iter().map(|line| line.line_height).collect())
        .unwrap_or_default()
}

pub(super) fn atlas_region(
    world: &World,
    glyph: &acacia_ui_text::ShapedGlyph,
    target_scale: f32,
) -> Option<acacia_ui_text::AtlasRegion> {
    let (key, _) = glyph.raster_keys(target_scale);
    world.resource::<GlyphAtlas>().lookup(&key).copied()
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

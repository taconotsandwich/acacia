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

pub const SCALED_TEXT_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#label { display: flex; color: #ffffff; font-size: 16px; line-height: 20px; }
</style></head><body><div id="label">Ag</div></body></html>"#;

/// DOM index of the text child under `#label`, which is where its shape lives.
pub fn scaled_text_node(world: &World, entity: acacia_core::Entity) -> u32 {
    let label = node_index(world, entity, "#label");
    canvas(world, entity).dom()
        .direct_text_nodes(label)
        .next()
        .expect("#label should carry a text child")
}

pub fn shaped_glyphs(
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

pub fn shaped_line_heights(world: &World, entity: acacia_core::Entity, node: u32) -> Vec<f32> {
    canvas(world, entity)
        .shaped_text
        .get(&node)
        .map(|shape| shape.lines.iter().map(|line| line.line_height).collect())
        .unwrap_or_default()
}

pub fn atlas_region(
    world: &World,
    glyph: &acacia_ui_text::ShapedGlyph,
    target_scale: f32,
) -> Option<acacia_ui_text::AtlasRegion> {
    let (key, _) = glyph.raster_keys(target_scale);
    world.resource::<GlyphAtlas>().lookup(&key).copied()
}

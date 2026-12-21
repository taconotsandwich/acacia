// What an authored `font-style` does: which face the text is set in, and what
// has to reshape when the slant changes.

/// The atlas key of every glyph of `node`, which names the bitmap the glyph is
/// rasterized into and so says which face it was set in.
pub fn raster_keys(world: &World, state: &MountedUIInstance, node: acacia_core::Entity) -> Vec<acacia_text::GlyphKey> {
    state
        .shaped_text(world, node)
        .expect("the text should be shaped")
        .lines
        .iter()
        .flat_map(|line| line.glyphs.iter())
        .map(|glyph| glyph.raster_keys(1.0).0)
        .collect()
}

/// The atlas keys of one `div` carrying `Handgloves` under `css`.
pub fn keys_under(css: &str) -> Vec<acacia_text::GlyphKey> {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "div {{ display: flex; font-size: 16px; line-height: 20px; {} }}",
            "</style>",
            "<div id=\"t\">Handgloves</div>"
        ),
        css
    );
    let (world, entity) = input_canvas(&html, 640, 320);
    let element = node_index(&world, entity, "#t");
    let store = world.resource::<UIDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");
    let text_node = world.get::<acacia_ecs::Children>(element).unwrap().0[0];
    raster_keys(&world, state, text_node)
}

/// Whether two runs draw the same glyphs of the same face at the same size out
/// of different bitmaps, which is what a slant the family cannot draw does.
pub fn same_glyphs_apart(a: &[acacia_text::GlyphKey], b: &[acacia_text::GlyphKey]) -> bool {
    a.len() == b.len()
        && !a.is_empty()
        && a.iter().zip(b).all(|(a, b)| {
            a.font_id == b.font_id
                && a.glyph_id == b.glyph_id
                && a.raster_size_tenths == b.raster_size_tenths
                && a != b
        })
}

/// How far below the canvas top `node` painted the top of its first line: where
/// its first visible glyph landed, less where that glyph sits inside the shape.
pub fn painted_line_top(world: &World, entity: acacia_core::Entity, node: u32) -> f32 {
    let state = canvas(world, entity);
    let glyph = state
        .shaped_text
        .get(&node)
        .unwrap()
        .lines
        .iter()
        .flat_map(|line| &line.glyphs)
        .find(|glyph| glyph.width > 0.0)
        .copied()
        .unwrap();
    let painted = node_glyphs(world, entity, node);
    painted[0].position[1] - glyph.y - glyph.raster_offset[1]
}

pub fn holding(world: &mut World, entity: acacia_core::Entity, text: &str) {
    let store = world.resource_mut::<UiDocumentStore>();
    let state = store.get_mut(entity).unwrap();
    let element = state.element_handle("f").unwrap();
    acacia_ui_mount::set_presentation_text(state, element, text).unwrap();
}

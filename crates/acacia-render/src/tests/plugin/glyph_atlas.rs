use super::*;
use acacia_ecs::World;

/// Places 3000px capitals until the world's glyph atlas turns one away: at its
/// largest size two of them fit side by side, and no third beside or below
/// them.
fn fill_glyph_atlas(world: &mut World) {
    let resources = world.resources();
    let mut fonts = resources.borrow_mut::<FontSystem>().unwrap();
    let mut atlas = resources.borrow_mut::<GlyphAtlas>().unwrap();
    let mut shaper = acacia_text::TextShaper::new(&mut fonts, 3000.0, 3600.0);
    let shaped = shaper.shape(
        &mut fonts,
        &acacia_text::PreparedText::verbatim("ABCDE"),
        acacia_text::TextAttributes::default(),
        f32::INFINITY,
    );
    acacia_text::populate_glyph_atlas(&shaped, &mut fonts, &mut atlas, 1.0);
}

#[test]
fn the_render_core_empties_a_full_glyph_atlas_at_the_end_of_a_frame() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    fill_glyph_atlas(&mut app.world);
    assert!(app.world.resource::<GlyphAtlas>().glyph_count() > 0);

    app.schedule.end_unrendered_frame(&mut app.world);

    assert_eq!(app.world.resource::<GlyphAtlas>().glyph_count(), 0);
}

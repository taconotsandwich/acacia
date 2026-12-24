use acacia_app::App;
use acacia_render::RenderCorePlugin;
use acacia_text::GlyphAtlas;
use acacia_ui_mount::test_support::systems::fill_glyph_atlas;

use crate::plugin::UIPlugin;

/// The first frame end empties the full atlas. The second follows a frame
/// whose text filled it again, so it keeps those glyphs; an atlas whose frame
/// ended twice in the first frame would have forgotten it was just emptied
/// and empty itself again.
fn assert_frames_end_once(mut app: App) {
    fill_glyph_atlas(&mut app.world);
    app.schedule.end_unrendered_frame(&mut app.world);
    assert_eq!(
        app.world.resource::<GlyphAtlas>().glyph_count(),
        0,
        "the full atlas empties"
    );

    fill_glyph_atlas(&mut app.world);
    let refilled = app.world.resource::<GlyphAtlas>().glyph_count();
    app.schedule.end_unrendered_frame(&mut app.world);

    assert_eq!(app.world.resource::<GlyphAtlas>().glyph_count(), refilled);
}

#[test]
fn the_ui_plugin_ends_the_frames_of_the_atlas_it_inserts() {
    let mut app = App::new();
    app.add_plugin(UIPlugin);
    assert_frames_end_once(app);
}

#[test]
fn the_atlas_frames_end_once_with_the_render_core_built_after_the_ui() {
    let mut app = App::new();
    app.add_plugin(UIPlugin);
    app.add_plugin(RenderCorePlugin);
    assert_frames_end_once(app);
}

#[test]
fn the_atlas_frames_end_once_with_the_render_core_built_before_the_ui() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.add_plugin(UIPlugin);
    assert_frames_end_once(app);
}

use super::*;
use acacia_render::RenderPipeline;

#[test]
fn plugin_registers_one_tilemap_contributor_and_no_render_feature() {
    let mut app = App::new();
    app.add_resource(RenderPipeline::new());
    app.add_plugin(TilemapRenderPlugin2D);
    app.add_plugin(TilemapRenderPlugin2D);

    let registry = app.world.resource::<RenderDrawRegistry2D>();
    assert!(registry.contains("acacia::tilemap"));
    let pipeline = app.world.resource::<RenderPipeline>();
    assert_eq!(pipeline.feature_count(), 0);
}

#[test]
fn plugin_registers_frame_resources_without_a_gpu() {
    let mut app = App::new();
    app.add_plugin(TilemapRenderPlugin2D);

    assert!(app.world.get_resource::<TilemapPreparedFrame>().is_some());
    assert!(app.world.get_resource::<TilemapFramePrepScratch>().is_some());
    assert!(app.world.get_resource::<TilemapGpuPreparedFrame>().is_some());
}

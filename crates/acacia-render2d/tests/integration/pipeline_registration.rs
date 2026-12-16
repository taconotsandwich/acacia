//! Verifies that `RenderPlugin2D` correctly wires `AcaciaSpritesFeature`
//! into the active `AcaciaRenderPipeline` resource.
//!
//! Complements `full_app_integration.rs`, which drives the prepare/draw
//! schedule but explicitly bypasses the `RenderPlugin2D → AcaciaRenderPipeline`
//! registration step (it calls `AcaciaSpritesFeature.build` on the graph
//! directly). Without this test the registration codepath is not exercised
//! anywhere end-to-end — the plugin could stop calling `add_feature` entirely
//! and every other test would still pass.
//!
//! Two test cases, mirroring the plugin's gate:
//! - With a `AcaciaRenderPipeline` resource present, the feature must be added.
//! - Without one, the plugin must not panic, and no `AcaciaRenderPipeline` should
//!   appear after the build (the warn-log branch).

use acacia_app::App;
use acacia_render::AcaciaRenderPipeline;
use acacia_render2d::RenderPlugin2D;

/// Stable ID exported by `AcaciaSpritesFeature::id()`. Hard-coded here on
/// purpose: if someone renames the feature without considering the impact on
/// scene serialization / editor IDs, this test will fail.
const SPRITE_FEATURE_ID: &str = "acacia::sprites";

#[test]
fn render2d_plugin_registers_feature_into_render_pipeline() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderPipeline::new());

    app.add_plugin(RenderPlugin2D);

    let pipeline = app
        .world
        .get_resource::<AcaciaRenderPipeline>()
        .expect("AcaciaRenderPipeline resource removed by RenderPlugin2D.build");

    let registered_ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    assert!(
        registered_ids.contains(&SPRITE_FEATURE_ID),
        "RenderPlugin2D did not register AcaciaSpritesFeature \
         (id = {SPRITE_FEATURE_ID:?}); pipeline features: {registered_ids:?}"
    );
    assert_eq!(
        pipeline.feature_count(),
        1,
        "expected exactly one feature registered by RenderPlugin2D"
    );
}

#[test]
fn render2d_plugin_no_op_when_render_pipeline_missing() {
    let mut app = App::new();
    // Intentionally NOT adding AcaciaRenderPipeline.

    // Plugin must not panic when its prerequisite resource is absent.
    app.add_plugin(RenderPlugin2D);

    assert!(
        app.world.get_resource::<AcaciaRenderPipeline>().is_none(),
        "RenderPlugin2D must not implicitly create a AcaciaRenderPipeline; \
         the warn-log branch should leave the world unchanged"
    );
}

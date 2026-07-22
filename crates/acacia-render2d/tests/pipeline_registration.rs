//! Verifies that `Render2DPlugin` correctly wires `Render2DFeature`
//! into the active `RenderPipeline` resource.
//!
//! Complements `full_app_integration.rs`, which drives the prepare/draw
//! schedule but explicitly bypasses the `Render2DPlugin → RenderPipeline`
//! registration step (it calls `Render2DFeature.build` on the graph
//! directly). Without this test the registration codepath is not exercised
//! anywhere end-to-end — the plugin could stop calling `add_feature` entirely
//! and every other test would still pass.
//!
//! Two test cases, mirroring the plugin's gate:
//! - With a `RenderPipeline` resource present, the feature must be added.
//! - Without one, the plugin must not panic, and no `RenderPipeline` should
//!   appear after the build (the warn-log branch).

use acacia_app::App;
use acacia_render::RenderPipeline;
use acacia_render2d::Render2DPlugin;

/// Stable ID exported by `Render2DFeature::id()`. Hard-coded here on
/// purpose: if someone renames the feature without considering the impact on
/// scene serialization / editor IDs, this test will fail.
const SPRITE_FEATURE_ID: &str = "acacia::render2d";

#[test]
fn render2d_plugin_registers_feature_into_render_pipeline() {
    let mut app = App::new();
    app.add_resource(RenderPipeline::new());

    app.add_plugin(Render2DPlugin);

    let pipeline = app
        .world
        .get_resource::<RenderPipeline>()
        .expect("RenderPipeline resource removed by Render2DPlugin.build");

    let registered_ids: Vec<&'static str> =
        pipeline.feature_info().iter().map(|info| info.id).collect();
    assert!(
        registered_ids.contains(&SPRITE_FEATURE_ID),
        "Render2DPlugin did not register Render2DFeature \
         (id = {SPRITE_FEATURE_ID:?}); pipeline features: {registered_ids:?}"
    );
    assert_eq!(
        pipeline.feature_count(),
        1,
        "expected exactly one feature registered by Render2DPlugin"
    );
}

#[test]
fn render2d_plugin_no_op_when_render_pipeline_missing() {
    let mut app = App::new();
    // Intentionally NOT adding RenderPipeline.

    // Plugin must not panic when its prerequisite resource is absent.
    app.add_plugin(Render2DPlugin);

    assert!(
        app.world.get_resource::<RenderPipeline>().is_none(),
        "Render2DPlugin must not implicitly create a RenderPipeline; \
         the warn-log branch should leave the world unchanged"
    );
}

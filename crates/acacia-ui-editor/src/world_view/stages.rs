use acacia_app::App;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_render::{AcaciaRenderer, FRAME_TARGET_GRAPH_OUTPUT};

pub fn add_plugins(app: &mut App) {
    let has_composite = app
        .world
        .get_resource::<AcaciaRenderer>()
        .is_some_and(|pipeline| pipeline.has_feature("acacia::composite"));
    if has_composite {
        app.add_plugin(acacia_ui::UIPlugin);
    } else if app
        .world
        .get_resource::<acacia_ui_mount::systems::UIFrameContext>()
        .is_none()
    {
        app.add_plugin(acacia_ui::UIPlugin::with_overlay_target(FRAME_TARGET_GRAPH_OUTPUT));
    }
}

pub fn add_pipeline_features(app: &mut App) {
    let Some(mut pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() else {
        return;
    };
    let depth = pipeline.has_feature("acacia::opaque") || pipeline.has_feature("acacia::gbuffer");
    let target = if pipeline.has_feature("acacia::tonemap") {
        "ldr"
    } else {
        FRAME_TARGET_GRAPH_OUTPUT
    };
    pipeline.add_feature(Box::new(acacia_ui_paint::AcaciaUIWorldSpaceFeature::new(target, depth)));
    pipeline.add_feature(Box::new(acacia_ui_paint::AcaciaUIScreenCameraTargetFeature::new(
        target, depth,
    )));
}

const UI_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-ui",
    order: 100,
    apply: add_plugins,
});

const UI_PIPELINE: WorldViewStage = WorldViewStage {
    package: "acacia-ui",
    order: 70,
    apply: add_pipeline_features,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(UI_APP);
    registry.add(UI_PIPELINE);
}

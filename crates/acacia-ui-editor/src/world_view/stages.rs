use acacia_app::App;

use acacia_editor_host::world_view::stages::{
    WORLD_VIEW_APP_STAGES, WORLD_VIEW_STAGES, WorldViewStage,
};
use acacia_render::RenderPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_ui::UiPlugin);
}

pub fn add_pipeline_features(app: &mut App) {
    let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() else {
        return;
    };
    pipeline.add_feature(Box::new(acacia_ui_paint::UiWorldSpaceFeature::default()));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiScreenCameraFeature));
}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static UI_APP: WorldViewStage = WorldViewStage {
    package: "acacia-ui",
    order: 100,
    apply: add_plugins,
};

#[linkme::distributed_slice(WORLD_VIEW_STAGES)]
static UI_PIPELINE: WorldViewStage = WorldViewStage {
    package: "acacia-ui",
    order: 70,
    apply: add_pipeline_features,
};

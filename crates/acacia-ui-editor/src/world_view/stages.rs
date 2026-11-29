use acacia_app::App;

use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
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

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_render::AcaciaRenderer;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_ui::UIPlugin);
}

pub fn add_pipeline_features(app: &mut App) {
    let Some(mut pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() else {
        return;
    };
    pipeline.add_feature(Box::new(acacia_ui_paint::AcaciaUIWorldSpaceFeature::default()));
    pipeline.add_feature(Box::new(acacia_ui_paint::AcaciaUIScreenCameraFeature));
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

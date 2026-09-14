use acacia_app::App;

use super::pipeline::EditorViewportPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_ui::UiPlugin);
}

pub fn add_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.add_feature(Box::new(acacia_ui_paint::UiWorldSpaceFeature::default()));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiScreenCameraFeature));
}

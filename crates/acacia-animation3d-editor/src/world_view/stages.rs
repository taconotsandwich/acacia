//! The plugin the acacia-animation3d package adds to the World View's app.

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};

fn add_animation(app: &mut App) {
    #[cfg(feature = "rendering3d")]
    app.add_plugin(acacia_animation3d::AnimationPlugin3D);
    #[cfg(not(feature = "rendering3d"))]
    app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static ANIMATION_APP: WorldViewStage = WorldViewStage {
    package: "acacia-animation3d",
    order: 20,
    apply: add_animation,
};

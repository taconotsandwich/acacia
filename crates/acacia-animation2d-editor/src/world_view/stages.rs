//! The plugin the acacia-animation2d package adds to the World View's app.

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};

fn add_animation(app: &mut App) {
    app.add_plugin(acacia_animation2d::AnimationPlugin2D);
}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static ANIMATION2D_APP: WorldViewStage = WorldViewStage {
    package: "acacia-animation2d",
    order: 31,
    apply: add_animation,
};

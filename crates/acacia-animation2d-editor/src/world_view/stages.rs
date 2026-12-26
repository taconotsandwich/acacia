//! The plugin the acacia-animation2d package adds to the World View's app.

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};

fn add_animation(app: &mut App) {
    app.add_plugin(acacia_animation2d::AnimationPlugin2D);
    app.add_plugin(acacia_animation2d::SkeletonRenderPlugin2D);
}

const ANIMATION2D_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-animation2d",
    order: 31,
    apply: add_animation,
});

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ANIMATION2D_APP);
}

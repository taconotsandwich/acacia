//! The 2D navigation plugin the acacia-navigation2d package adds to the World
//! View's app.

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_navigation2d::NavigationPlugin2D;

fn add_plugin(app: &mut App) {
    app.add_plugin(NavigationPlugin2D);
}

const NAVIGATION2D_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-navigation2d",
    order: 50,
    apply: add_plugin,
});

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(NAVIGATION2D_APP);
}

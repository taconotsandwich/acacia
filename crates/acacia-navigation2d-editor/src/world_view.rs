//! The 2D navigation plugin the acacia-navigation2d package adds to the World
//! View's app.

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};
use acacia_navigation2d::NavigationPlugin2D;

fn add_plugin(app: &mut App) {
    app.add_plugin(NavigationPlugin2D);
}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static NAVIGATION2D_APP: WorldViewStage = WorldViewStage {
    package: "acacia-navigation2d",
    order: 50,
    apply: add_plugin,
};

//! The 2D physics plugin the acacia-physics2d package adds to the World View's
//! app.

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};

fn add_physics(app: &mut App) {
    app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static PHYSICS_APP: WorldViewStage = WorldViewStage {
    package: "acacia-physics2d",
    order: 40,
    apply: add_physics,
};

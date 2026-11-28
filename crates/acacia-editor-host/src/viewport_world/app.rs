use crate::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};
use acacia_app::App;

fn add_physics(app: &mut App) {
    app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static PHYSICS_APP: WorldViewStage = WorldViewStage {
    package: "acacia-physics2d",
    order: 40,
    apply: add_physics,
};

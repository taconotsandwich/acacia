//! The 2D physics plugin the acacia-physics2d package adds to the World View's
//! app.

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};

fn add_physics(app: &mut App) {
    app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
}

const PHYSICS_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-physics2d",
    order: 40,
    apply: add_physics,
});

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PHYSICS_APP);
}

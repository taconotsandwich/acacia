use crate::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};
use acacia_app::App;

#[cfg(feature = "editor-package-acacia-animation3d")]
fn add_animation(app: &mut App) {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    app.add_plugin(acacia_animation3d::AnimationPlugin3D);
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
}

#[cfg(feature = "editor-package-acacia-animation3d")]
#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static ANIMATION_APP: WorldViewStage = WorldViewStage {
    package: "acacia-animation3d",
    order: 20,
    apply: add_animation,
};

#[cfg(feature = "editor-package-acacia-physics2d")]
fn add_physics(app: &mut App) {
    app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
}

#[cfg(feature = "editor-package-acacia-physics2d")]
#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static PHYSICS_APP: WorldViewStage = WorldViewStage {
    package: "acacia-physics2d",
    order: 40,
    apply: add_physics,
};

#[cfg(all(test, feature = "editor-package-acacia-animation3d"))]
#[path = "../tests/viewport_world/app/mod.rs"]
mod tests;

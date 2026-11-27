use crate::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};
use acacia_app::App;

#[cfg(feature = "editor-package-acacia-animation2d")]
fn add_animation(app: &mut App) {
    app.add_plugin(acacia_animation2d::AnimationPlugin2D);
}

#[cfg(feature = "editor-package-acacia-animation2d")]
#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static ANIMATION2D_APP: WorldViewStage = WorldViewStage {
    package: "acacia-animation2d",
    order: 31,
    apply: add_animation,
};

#[cfg(feature = "editor-package-acacia-terrain2d")]
fn add_terrain(app: &mut App) {
    app.add_plugin(acacia_terrain::terrain2d::TerrainPlugin2D);
    app.add_plugin(acacia_terrain::terrain2d::TerrainRenderPlugin2D);
}

#[cfg(feature = "editor-package-acacia-terrain2d")]
#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static TERRAIN2D_APP: WorldViewStage = WorldViewStage {
    package: "acacia-terrain2d",
    order: 33,
    apply: add_terrain,
};

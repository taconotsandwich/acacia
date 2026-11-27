use acacia_app::App;

use crate::world_view::stages::{WORLD_VIEW_APP_STAGES, WORLD_VIEW_STAGES, WorldViewStage};

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_tilemap::TilemapPlugin);
    app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
}

pub fn remove_pipeline_features(_app: &mut App) {}

pub fn add_pipeline_features(_app: &mut App) {}

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static TILEMAP_APP: WorldViewStage = WorldViewStage {
    package: "acacia-tilemap",
    order: 60,
    apply: add_plugins,
};

#[linkme::distributed_slice(WORLD_VIEW_STAGES)]
static TILEMAP_REMOVE: WorldViewStage = WorldViewStage {
    package: "acacia-tilemap",
    order: 10,
    apply: remove_pipeline_features,
};

#[linkme::distributed_slice(WORLD_VIEW_STAGES)]
static TILEMAP_ADD: WorldViewStage = WorldViewStage {
    package: "acacia-tilemap",
    order: 50,
    apply: add_pipeline_features,
};

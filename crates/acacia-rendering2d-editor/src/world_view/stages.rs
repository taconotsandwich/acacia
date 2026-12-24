//! The plugins and render features the acacia-rendering2d package adds to
//! the World View's app.

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_render::AcaciaRenderer;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render2d::{AcaciaSpritesFeature, AcaciaWorldSpritesFeature};

/// The sprites the scene camera sees draw into `hdr` among its meshes, and a
/// `Camera2D`'s layer draws over the tone-mapped image, as in a player's 3D
/// chain, until the opened project places it.
fn add_pipeline_features(app: &mut App) {
    if let Some(mut pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() {
        pipeline.add_feature(Box::new(AcaciaWorldSpritesFeature));
        pipeline.add_feature(Box::new(AcaciaSpritesFeature::camera_2d_layer("ldr")));
    }
}

const RENDER2D_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-rendering2d",
    order: 30,
    apply: |app| {
        app.add_plugin(acacia_render2d::SpritePlugin);
    },
});

const RENDER2D_PREP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-rendering2d",
    order: 32,
    apply: |app| {
        app.add_plugin(acacia_render2d::SpriteRenderPrepPlugin);
    },
});

const RENDER2D_CONSTRUCTORS: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-rendering2d",
    order: 34,
    apply: |app| {
        acacia_render2d::register_authored_feature_constructors(&mut RenderFeatureConstructorRegistry::ensure_in(
            &mut app.world,
        ));
    },
});

const RENDER2D_FEATURES: WorldViewStage = WorldViewStage {
    package: "acacia-rendering2d",
    order: 60,
    apply: add_pipeline_features,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(RENDER2D_APP);
    registry.add(RENDER2D_PREP);
    registry.add(RENDER2D_CONSTRUCTORS);
    registry.add(RENDER2D_FEATURES);
}

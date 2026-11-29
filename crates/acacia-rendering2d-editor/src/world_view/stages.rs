//! The plugins, render features and renderer the acacia-rendering2d package
//! adds to the World View's app.

use acacia_app::App;
use acacia_ecs::World;
use acacia_editor_host::world_view::stages::{
    WorldViewAppStage, WorldViewRendererStage, WorldViewStage,
};
use acacia_render::config::{PipelineConfig, RenderFeatureConstructorRegistry};
use acacia_render::{CameraRenderers, CameraSourceKind, RenderPipeline};
use acacia_render2d::SpritesFeature;

/// The sprites the scene camera sees draw into `hdr` among its meshes, and a
/// `Camera2D`'s layer draws over the tone-mapped image, as in a player's 3D
/// chain, until the opened project places it.
fn add_pipeline_features(app: &mut App) {
    if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
        acacia_render::config::insert_feature_in_canonical_order(
            pipeline,
            Box::new(SpritesFeature::world_sprites()),
        );
        pipeline.add_feature(Box::new(SpritesFeature::camera2d_layer("ldr")));
    }
}

/// Draw a 2D-only project's 2D cameras with the pipeline prepared for its
/// authored renderer, and sort its sprites as it says.
fn finish_scene_renderer(
    world: &mut World,
    config: &PipelineConfig,
    prepared: Option<RenderPipeline>,
) {
    if let Some(pipeline) = prepared {
        world
            .resource_mut::<CameraRenderers>()
            .insert_kind(CameraSourceKind::Camera2D, pipeline);
    }
    acacia_render2d::apply_sort_settings(world, config);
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
        acacia_render2d::register_authored_feature_constructors(
            RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
        );
    },
});

const RENDER2D_FEATURES: WorldViewStage = WorldViewStage {
    package: "acacia-rendering2d",
    order: 60,
    apply: add_pipeline_features,
};

const RENDER2D_RENDERER: WorldViewRendererStage = WorldViewRendererStage {
    package: "acacia-rendering2d",
    prepare: super::composition::prepare_scene_renderer,
    finish: finish_scene_renderer,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(RENDER2D_APP);
    registry.add(RENDER2D_PREP);
    registry.add(RENDER2D_CONSTRUCTORS);
    registry.add(RENDER2D_FEATURES);
    registry.add(RENDER2D_RENDERER);
}

#[cfg(test)]
#[path = "../tests/world_view/stages.rs"]
mod tests;

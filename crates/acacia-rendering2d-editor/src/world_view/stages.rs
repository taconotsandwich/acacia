//! The plugins and render features the acacia-rendering2d package adds to
//! the World View's app.

use acacia_app::App;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_render::AcaciaRenderer;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render2d::{AcaciaSpritesFeature, AcaciaWorldSpritesFeature};

fn has_3d_scene(pipeline: &AcaciaRenderer) -> bool {
    pipeline.has_feature("acacia::opaque") || pipeline.has_feature("acacia::gbuffer")
}

/// In a 3D World View the sprites the scene camera sees draw into `hdr` among
/// its meshes, and a `Camera2D`'s layer draws over the tone-mapped image until
/// the opened project places it. In a 2D-only World View `Camera2D` renders
/// directly into `hdr` before a linked tone map or into the frame output.
fn add_pipeline_features(app: &mut App) {
    let mut install_2d_jobs = false;
    if let Some(mut pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() {
        if has_3d_scene(&pipeline) {
            pipeline.add_feature(Box::new(AcaciaWorldSpritesFeature));
            pipeline.add_feature(Box::new(AcaciaSpritesFeature::camera_2d_layer("ldr")));
        } else {
            let target = if pipeline.has_feature("acacia::tonemap") {
                "hdr"
            } else {
                acacia_render::FRAME_TARGET_GRAPH_OUTPUT
            };
            pipeline.add_feature(Box::new(AcaciaSpritesFeature::with_target(target)));
            install_2d_jobs = true;
        }
    }
    if install_2d_jobs {
        app.add_plugin(acacia_render2d::Camera2DJobsPlugin);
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

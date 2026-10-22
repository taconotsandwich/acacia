use std::path::Path;

use acacia_app::App;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::RenderPipeline;
use acacia_render2d::{RenderFeature2D, RENDER2D_FEATURE_ID};

use super::pipeline::EditorViewportPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_render2d::SpritePlugin);
    #[cfg(feature = "editor-package-acacia-animation2d")]
    app.add_plugin(acacia_animation2d::AnimationPlugin2D);
    app.add_plugin(acacia_render2d::SpriteRenderPrepPlugin);
    #[cfg(feature = "editor-package-acacia-terrain2d")]
    {
        app.add_plugin(acacia_terrain::terrain2d::TerrainPlugin2D);
        app.add_plugin(acacia_terrain::terrain2d::TerrainRenderPlugin2D);
    }
    // The editor composes SpriteRenderPrepPlugin rather than RenderPlugin2D, so
    // the 2D authored-feature constructor arrives with no plugin. Register it
    // here so the Game View can apply an authored 2D renderer like built players.
    acacia_render2d::register_authored_feature_constructors(
        RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
    );
}

pub fn remove_pipeline_features(_pipeline: &mut EditorViewportPipeline<'_>) {}

/// The sprites the scene camera sees draw into `hdr` among its meshes, and a
/// `Camera2D`'s layer draws over the tone-mapped image, as in a player's 3D
/// chain, until [`place_camera2d_layer`] places it for a project.
pub fn add_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.insert_feature_in_canonical_order(Box::new(RenderFeature2D::world_sprites()));
    pipeline.add_feature(Box::new(RenderFeature2D::camera2d_layer("ldr")));
}

/// Draw the `Camera2D` layer where the player of the project at
/// `project_root` draws it: into `hdr` just before the tone map, or into
/// `ldr` just after it.
pub fn place_camera2d_layer(pipeline: &mut EditorViewportPipeline<'_>, project_root: &Path) {
    let tone_mapped = player_tone_maps_2d_layer(project_root);
    let (Some(layer), Some(tonemap)) = (
        pipeline.feature_index(RENDER2D_FEATURE_ID),
        pipeline.feature_index("acacia::tonemap"),
    ) else {
        return;
    };
    let enabled = pipeline.feature_enabled(RENDER2D_FEATURE_ID).unwrap();
    pipeline.remove_feature(RENDER2D_FEATURE_ID);
    let tonemap = if layer < tonemap {
        tonemap - 1
    } else {
        tonemap
    };
    let (index, target) = if tone_mapped {
        (tonemap, "hdr")
    } else {
        (tonemap + 1, "ldr")
    };
    pipeline.insert_feature(index, Box::new(RenderFeature2D::camera2d_layer(target)));
    pipeline.set_feature_enabled(RENDER2D_FEATURE_ID, enabled);
}

/// Whether the `Camera2D` layer draws into the `hdr` the tone map reads.
pub fn camera2d_layer_tone_mapped(app: &App) -> bool {
    let Some(pipeline) = app.world.get_resource::<RenderPipeline>() else {
        return false;
    };
    matches!(
        (
            pipeline.feature_index(RENDER2D_FEATURE_ID),
            pipeline.feature_index("acacia::tonemap"),
        ),
        (Some(layer), Some(tonemap)) if layer < tonemap
    )
}

/// A 2D-only player hosting the shared post effects draws its 2D layer into
/// the `hdr` its tone map reads, unless it lights its sprites, as the
/// runtime composes it with `RenderPlugin2D`. Any other player, and a project
/// without a readable manifest, draws the layer over the tone-mapped image.
fn player_tone_maps_2d_layer(project_root: &Path) -> bool {
    super::composition::project_composition(project_root)
        == super::composition::ProjectComposition::ToneMapped
}

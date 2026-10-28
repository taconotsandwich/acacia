//! Plugins for the sprites feature and sprite frame preparation.
//!
//! Lives in the same crate as the data foundation (`SpritePlugin`) but is a
//! distinct plugin so headless / server builds that don't initialise the GPU
//! pipeline can opt out by bundling only `SpritePlugin`.

use acacia_app::{App, Plugin};
use acacia_render::config::{insert_feature_in_canonical_order, RenderFeatureConstructorRegistry};
use acacia_render::{
    CameraRenderers, CameraSourceKind, InterleavedCameraJobs, RenderOutputPreparers,
    RenderPipeline, FRAME_TARGET_GRAPH_OUTPUT,
};

use crate::atlas_upload::register_atlas_upload_system;
use crate::camera_jobs::{
    interleaved_camera2d_jobs, plan_interleaved_camera2d, prepare_render2d_output,
    render_interleaved_camera2d,
};
use crate::frame_prep::register_frame_prep_system;
use crate::render_feature::{RenderDrawRegistry2D, SpritesFeature, SPRITE_COLOR_TARGET};
use crate::render_resources::register_lazy_init_system;
use crate::view_uniform::register_view_uniform_system;

pub struct SpriteRenderPrepPlugin;

impl Plugin for SpriteRenderPrepPlugin {
    fn build(&self, app: &mut App) {
        register_sprite_render_prep(app);
    }
}

/// Installs Acacia's one 2D painter pass and the sprite preparation that feeds it.
pub struct RenderPlugin2D;

impl Plugin for RenderPlugin2D {
    fn build(&self, app: &mut App) {
        let light2d_active = light2d_active(&app.world);
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            insert_sprites_features(pipeline, light2d_active);
        } else {
            tracing::warn!(
                "RenderPlugin2D: RenderPipeline resource missing; sprites feature not registered"
            );
        }
        register_sprite_render_prep(app);
        // Register the authored sprite features this package owns. RenderPlugin2D is
        // only added when the composition includes acacia-rendering2d, so the
        // registry mirrors the compiled package composition by construction.
        register_authored_feature_constructors(RenderFeatureConstructorRegistry::ensure_in(
            &mut app.world,
        ));
    }
}

/// Renders each `Camera2D` as its own job in a composition whose live pipeline
/// belongs to `Camera3D`, ordered among the `Camera3D` jobs. That pipeline ends
/// in the 3D post chain, which would overwrite what earlier cameras drew, so a
/// `Camera2D` job draws through a chain that paints its sprites into the frame.
pub struct InterleavedCamera2DPlugin;

impl Plugin for InterleavedCamera2DPlugin {
    fn build(&self, app: &mut App) {
        let light2d_active = light2d_active(&app.world);
        let mut chain = RenderPipeline::new();
        #[cfg(feature = "lighting-2d")]
        if light2d_active {
            acacia_light2d::add_light2d_render_features(&mut chain);
        }
        insert_sprites_features(&mut chain, light2d_active);
        if app.world.get_resource::<CameraRenderers>().is_none() {
            app.add_resource(CameraRenderers::default());
        }
        app.world
            .resource_mut::<CameraRenderers>()
            .insert_kind(CameraSourceKind::Camera2D, chain);
        app.add_resource(InterleavedCameraJobs {
            cameras: interleaved_camera2d_jobs,
            render: render_interleaved_camera2d,
            plan: plan_interleaved_camera2d,
        });
    }
}

/// Register the 2D layer and 3D world-sprites constructors owned by this package.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    // An authored 2D renderer configures the `Camera2D` layer; in a 3D chain
    // the sprites the 3D cameras see draw in their own feature.
    registry.register("acacia::sprites", |_settings, _context| {
        Ok(Box::new(SpritesFeature::camera2d_layer("ldr")))
    });
    registry.register("acacia::world_sprites", |_settings, context| {
        if context != acacia_render::config::RendererContext::Renderer3D {
            return Err("world sprites require a 3D renderer".to_string());
        }
        Ok(Box::new(SpritesFeature::world_sprites()))
    });
}

fn register_sprite_render_prep(app: &mut App) {
    if app.world.get_resource::<RenderDrawRegistry2D>().is_none() {
        app.add_resource(RenderDrawRegistry2D::new());
    }
    register_lazy_init_system(app);
    register_view_uniform_system(app);
    register_atlas_upload_system(app);
    register_frame_prep_system(app);
    if app.world.get_resource::<RenderOutputPreparers>().is_none() {
        app.add_resource(RenderOutputPreparers::default());
    }
    app.world.resource_mut::<RenderOutputPreparers>().register(
        &["acacia::sprites", "acacia::world_sprites"],
        prepare_render2d_output,
    );
}

#[cfg(feature = "lighting-2d")]
fn light2d_active(world: &acacia_ecs::World) -> bool {
    world
        .get_resource::<acacia_light2d::LightActive2D>()
        .is_some()
}

#[cfg(not(feature = "lighting-2d"))]
fn light2d_active(_world: &acacia_ecs::World) -> bool {
    false
}

fn insert_sprites_features(pipeline: &mut RenderPipeline, light2d_active: bool) {
    // In a 3D chain the sprites a 3D camera sees draw into `hdr` among its
    // meshes, and a `Camera2D`'s layer draws over the tone-mapped image.
    let has_3d =
        pipeline.has_feature("acacia::opaque_unlit") || pipeline.has_feature("acacia::gbuffer");
    if has_3d {
        insert_feature_in_canonical_order(pipeline, Box::new(SpritesFeature::world_sprites()));
    }
    let layer = |target: &'static str| {
        Box::new(if has_3d {
            SpritesFeature::camera2d_layer(target)
        } else {
            SpritesFeature::with_target(target)
        })
    };
    let lit_target = if light2d_active {
        Some(SPRITE_COLOR_TARGET)
    } else {
        None
    };
    if let (Some(target), Some(light2d_index)) =
        (lit_target, pipeline.feature_index("acacia::light2d"))
    {
        pipeline.insert_feature(light2d_index, layer(target));
        return;
    }
    // A pure-2D pipeline hosting the shared post chain has no other producer of
    // the `hdr` slot tonemap consumes, so the painter pass fills it.
    if lit_target.is_none() && !has_3d {
        if let Some(tonemap_index) = pipeline.feature_index("acacia::tonemap") {
            pipeline.insert_feature(tonemap_index, layer("hdr"));
            return;
        }
    }
    if let Some(composite_index) = pipeline.feature_index("acacia::composite") {
        let target = lit_target.unwrap_or("ldr");
        pipeline.insert_feature(composite_index, layer(target));
    } else {
        let target = lit_target.unwrap_or(FRAME_TARGET_GRAPH_OUTPUT);
        pipeline.add_feature(layer(target));
    }
}

#[cfg(test)]
#[path = "tests/render_plugin/mod.rs"]
mod tests;

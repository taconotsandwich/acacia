//! Plugins for the sprites feature and sprite frame preparation.
//!
//! Lives in the same crate as the data foundation (`SpritePlugin`) but is a
//! distinct plugin so headless / server builds that don't initialise the GPU
//! pipeline can opt out by bundling only `SpritePlugin`.

use acacia_app::{App, Plugin};
use acacia_render::config::{RenderFeatureConstructorRegistry, RenderFeatureDescriptor};
use acacia_render::{
    AcaciaRenderer, CameraRenderers, CameraSourceKind, FRAME_TARGET_GRAPH_OUTPUT, RenderOutputPreparers,
};

use crate::atlas_upload::register_atlas_upload_system;
use crate::camera_jobs::{prepare_render2d_output, register_camera2d_jobs};
use crate::frame_prep::register_frame_prep_system;
use crate::render_feature::feature::{AcaciaSpritesFeature, AcaciaWorldSpritesFeature};
use crate::render_feature::{RenderDrawRegistry2D, SPRITE_COLOR_TARGET};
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
        if let Some(pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() {
            insert_sprites_features(pipeline, light2d_active);
        } else {
            tracing::warn!("RenderPlugin2D: AcaciaRenderer resource missing; sprites feature not registered");
        }
        register_sprite_render_prep(app);
        // Register the authored sprite features this package owns. RenderPlugin2D is
        // only added when the composition includes acacia-rendering2d, so the
        // registry mirrors the compiled package composition by construction.
        register_authored_feature_constructors(RenderFeatureConstructorRegistry::ensure_in(&mut app.world));
    }
}

/// Renders each active `Camera2D` as its own job in a 2D composition, lowest
/// priority first, so the active camera renders last.
pub struct Camera2DJobsPlugin;

impl Plugin for Camera2DJobsPlugin {
    fn build(&self, app: &mut App) {
        register_camera2d_jobs(&mut app.world);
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
        let mut chain = AcaciaRenderer::new();
        #[cfg(feature = "lighting-2d")]
        if light2d_active {
            acacia_light2d::add_light_2d_render_features(&mut chain);
        }
        insert_sprites_features(&mut chain, light2d_active);
        if app.world.get_resource::<CameraRenderers>().is_none() {
            app.add_resource(CameraRenderers::default());
        }
        app.world
            .resource_mut::<CameraRenderers>()
            .insert_kind(CameraSourceKind::Camera2D, chain);
        register_camera2d_jobs(&mut app.world);
    }
}

/// Register the 2D layer and 3D world-sprites features owned by this
/// package, and the settings of a 2D renderer, into `registry`.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    // An authored 2D renderer configures the `Camera2D` layer; in a 3D chain
    // the sprites the 3D cameras see draw in their own feature.
    let sprites = RenderFeatureDescriptor::from_feature(
        &AcaciaSpritesFeature::camera_2d_layer("ldr"),
        "AcaciaSpritesFeatureAsset",
    )
    .with_kinds(&[CameraSourceKind::Camera2D]);
    registry.register(sprites, |_kind| {
        Ok(Box::new(AcaciaSpritesFeature::camera_2d_layer("ldr")))
    });
    let world_sprites =
        RenderFeatureDescriptor::from_feature(&AcaciaWorldSpritesFeature, "AcaciaWorldSpritesFeatureAsset")
            .with_kinds(&[CameraSourceKind::Camera3D]);
    registry.register(world_sprites, |kind| {
        if kind != CameraSourceKind::Camera3D {
            return Err("world sprites require a 3D renderer".into());
        }
        Ok(Box::new(AcaciaWorldSpritesFeature))
    });
    registry.register_renderer_settings(CameraSourceKind::Camera2D, crate::sort::renderer_settings_schema());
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
    app.world
        .resource_mut::<RenderOutputPreparers>()
        .register(&["acacia::sprites", "acacia::world_sprites"], prepare_render2d_output);
    // A 2D renderer's sort settings apply whenever the renderers are
    // assembled with it as the Camera2D default.
    if app.world.get_resource::<CameraRenderers>().is_none() {
        app.add_resource(CameraRenderers::default());
    }
    app.world
        .resource_mut::<CameraRenderers>()
        .register_kind_settings(CameraSourceKind::Camera2D, crate::sort::apply_sort_settings);
}

#[cfg(feature = "lighting-2d")]
fn light2d_active(world: &acacia_ecs::World) -> bool {
    world.get_resource::<acacia_light2d::LightActive2D>().is_some()
}

#[cfg(not(feature = "lighting-2d"))]
fn light2d_active(_world: &acacia_ecs::World) -> bool {
    false
}

fn insert_sprites_features(pipeline: &mut AcaciaRenderer, light2d_active: bool) {
    // In a 3D chain the sprites a 3D camera sees draw into `hdr` among its
    // meshes, and a `Camera2D`'s layer draws over the tone-mapped image.
    let has_3d = pipeline.has_feature("acacia::opaque") || pipeline.has_feature("acacia::gbuffer");
    if has_3d {
        pipeline.add_feature(Box::new(AcaciaWorldSpritesFeature));
    }
    let layer = |target: &'static str| {
        Box::new(if has_3d {
            AcaciaSpritesFeature::camera_2d_layer(target)
        } else {
            AcaciaSpritesFeature::with_target(target)
        })
    };
    let lit_target = if light2d_active {
        Some(SPRITE_COLOR_TARGET)
    } else {
        None
    };
    let target = match lit_target {
        Some(target) if pipeline.has_feature("acacia::light2d") => target,
        // A pure-2D pipeline hosting the shared post chain has no other
        // producer of the `hdr` slot tonemap consumes, so the painter pass
        // fills it.
        None if !has_3d && pipeline.has_feature("acacia::tonemap") => "hdr",
        _ if pipeline.has_feature("acacia::composite") => lit_target.unwrap_or("ldr"),
        _ => lit_target.unwrap_or(FRAME_TARGET_GRAPH_OUTPUT),
    };
    pipeline.add_feature(layer(target));
}

#[cfg(test)]
#[path = "tests/render_plugin/mod.rs"]
mod tests;

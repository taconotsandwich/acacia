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
        if let Some(mut pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() {
            insert_sprites_features(&mut pipeline, light2d_active);
        } else {
            tracing::warn!("RenderPlugin2D: AcaciaRenderer resource missing; sprites feature not registered");
        }
        register_sprite_render_prep(app);
        app.world
            .resource_mut::<CameraRenderers>()
            .register_baseline_hook(ensure_sprites_features);
        // Register the authored sprite features this package owns. RenderPlugin2D is
        // only added when the composition includes acacia-rendering2d, so the
        // registry mirrors the compiled package composition by construction.
        register_authored_feature_constructors(&mut RenderFeatureConstructorRegistry::ensure_in(&mut app.world));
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
        let mut renderers = app.world.resource_mut::<CameraRenderers>();
        renderers.insert_kind(CameraSourceKind::Camera2D, chain);
        renderers.register_baseline_hook(reconcile_sprites_features);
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
        "acacia.render2d.spritesfeature",
    )
    .with_kinds(&[CameraSourceKind::Camera2D]);
    registry.register(sprites, |_kind| {
        Ok(Box::new(AcaciaSpritesFeature::camera_2d_layer("ldr")))
    });
    let world_sprites =
        RenderFeatureDescriptor::from_feature(&AcaciaWorldSpritesFeature, "acacia.render2d.worldspritesfeature")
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
    app.world
        .resource_mut::<CameraRenderers>()
        .register_kind_culler(CameraSourceKind::Camera2D, crate::render_feature::cull_2d_entities);
}

#[cfg(feature = "lighting-2d")]
fn light2d_active(world: &acacia_ecs::World) -> bool {
    world.get_resource::<acacia_light2d::LightActive2D>().is_some()
}

#[cfg(not(feature = "lighting-2d"))]
fn light2d_active(_world: &acacia_ecs::World) -> bool {
    false
}

fn desired_sprites_target(pipeline: &AcaciaRenderer, has_3d: bool, light2d_active: bool) -> &'static str {
    let lit = light2d_active || pipeline.has_feature("acacia::light2d");
    if lit {
        SPRITE_COLOR_TARGET
    } else if !has_3d && pipeline.has_feature("acacia::tonemap") {
        // A pure-2D pipeline hosting the shared post chain has no other
        // producer of the `hdr` slot tonemap consumes, so the painter pass
        // fills it.
        "hdr"
    } else if pipeline.has_feature("acacia::composite") {
        "ldr"
    } else {
        FRAME_TARGET_GRAPH_OUTPUT
    }
}

fn build_sprites_feature(has_3d: bool, target: &'static str) -> Box<AcaciaSpritesFeature> {
    Box::new(if has_3d {
        AcaciaSpritesFeature::camera_2d_layer(target)
    } else {
        AcaciaSpritesFeature::with_target(target)
    })
}

/// Whether 3D cameras render through `pipeline`: it draws meshes, or the
/// sprites a 3D camera sees without any mesh.
fn is_3d_chain(pipeline: &AcaciaRenderer) -> bool {
    ["acacia::opaque", "acacia::gbuffer", crate::WORLD_SPRITES_FEATURE_ID]
        .into_iter()
        .any(|id| pipeline.has_feature(id))
}

fn insert_sprites_features(pipeline: &mut AcaciaRenderer, light2d_active: bool) {
    // In a 3D chain the sprites a 3D camera sees draw into `hdr` among its
    // meshes, and a `Camera2D`'s layer draws over the tone-mapped image.
    let has_3d = is_3d_chain(pipeline);
    if has_3d && !pipeline.has_feature(crate::WORLD_SPRITES_FEATURE_ID) {
        pipeline.add_feature(Box::new(AcaciaWorldSpritesFeature));
    }
    let target = desired_sprites_target(pipeline, has_3d, light2d_active);
    pipeline.add_feature(build_sprites_feature(has_3d, target));
}

/// Ensure `acacia::sprites` (and `acacia::world_sprites` when 3D features are
/// present) exists and has reconciled target and layer in `pipeline`.
fn ensure_sprites_features(pipeline: &mut AcaciaRenderer) {
    if pipeline.has_feature(crate::SPRITES_FEATURE_ID) {
        reconcile_sprites_features(pipeline);
    } else {
        insert_sprites_features(pipeline, false);
    }
}

/// Reconcile `acacia::sprites` and `acacia::world_sprites` against the full set
/// of registered pipeline features when assembly builds the baseline, so plugin
/// registration order cannot pin sprites to the wrong layer or target.
fn reconcile_sprites_features(pipeline: &mut AcaciaRenderer) {
    let Some(info) = pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == crate::SPRITES_FEATURE_ID)
    else {
        return;
    };
    let has_3d = is_3d_chain(pipeline);
    if has_3d && !pipeline.has_feature(crate::WORLD_SPRITES_FEATURE_ID) {
        pipeline.add_feature(Box::new(AcaciaWorldSpritesFeature));
    }
    let target = desired_sprites_target(pipeline, has_3d, false);
    pipeline.remove_feature(crate::SPRITES_FEATURE_ID);
    pipeline.add_feature_enabled(build_sprites_feature(has_3d, target), info.enabled);
}

#[cfg(test)]
#[path = "tests/render_plugin/mod.rs"]
mod tests;

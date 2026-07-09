//! `SpritePlugin` registers the 2D foundation + the renderer components:
//! transforms, Camera2D, sort markers, SpriteRenderer2D, Animator2D,
//! ParallaxOffset, the animator/parallax systems, the importer-emitted asset
//! loaders, and all `.node` descriptors.
//!
//! Data-only. GPU rendering is the responsibility of `SpriteRenderPlugin`
//! (in `crate::render_plugin`); headless / server builds skip that plugin.

use acacia_app::{App, Plugin};
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::Phase;
#[cfg(feature = "lighting-2d")]
use acacia_light2d::Light2DViewport;
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;

use crate::animation::{animator2d_tick_system, Animator2D};
use crate::animator2d_serde::register_animator2d_descriptor;
use crate::camera2d::{
    camera2d_sources_into, sync_camera2d_projection_system, Camera2D, Camera2DSyncScratch,
    PixelsPerUnit, ScreenSize,
};
use crate::camera2d_serde::register_camera2d_descriptor;
#[cfg(feature = "lighting-2d")]
use crate::light2d_viewport::register_light2d_viewport_system;
use crate::loader::{AnimationClip2DLoader, SpriteLoader, TextureAtlasLoader};
use crate::parallax::{parallax_offset_system, ParallaxOffset, ParallaxOffsetScratch};
use crate::renderer::SpriteRenderer2D;
use crate::sort::{
    IsometricProjection, IsometricSort, ParallaxLayer, SortLayers, YSort, YSortScale,
};
use crate::sort_serde::{
    register_isometric_sort_descriptor, register_parallax_layer_descriptor,
    register_ysort_descriptor,
};
use crate::sprite_renderer_serde::register_sprite_renderer_descriptor;
use crate::visibility::VisibilityBitset2D;

pub struct SpritePlugin;

impl Plugin for SpritePlugin {
    fn build(&self, app: &mut App) {
        // ECS component registration.
        app.world
            .register_component::<LocalTransform2D>("LocalTransform2D");
        app.world
            .register_component::<GlobalTransform2D>("GlobalTransform2D");
        app.world.register_component::<Camera2D>("Camera2D");
        app.world.register_component::<YSort>("YSort");
        app.world
            .register_component::<IsometricSort>("IsometricSort");
        app.world
            .register_component::<ParallaxLayer>("ParallaxLayer");
        app.world
            .register_component::<ParallaxOffset>("ParallaxOffset");
        app.world
            .register_component::<SpriteRenderer2D>("SpriteRenderer2D");
        app.world.register_component::<Animator2D>("Animator2D");

        // Node-file descriptor registration (silently no-op when the
        // NodeComponentRegistry resource isn't present — e.g., headless tests
        // that don't need .node round-trip).
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_camera2d_descriptor(registry);
            register_ysort_descriptor(registry);
            register_isometric_sort_descriptor(registry);
            register_parallax_layer_descriptor(registry);
            register_sprite_renderer_descriptor(registry);
            register_animator2d_descriptor(registry);
        }

        // Resource defaults.
        if app.world.get_resource::<SortLayers>().is_none() {
            app.add_resource(SortLayers::defaults());
        }
        if app.world.get_resource::<IsometricProjection>().is_none() {
            app.add_resource(IsometricProjection::default());
        }
        if app.world.get_resource::<YSortScale>().is_none() {
            app.add_resource(YSortScale::default());
        }
        if app.world.get_resource::<PixelsPerUnit>().is_none() {
            app.add_resource(PixelsPerUnit::default());
        }
        if app.world.get_resource::<ScreenSize>().is_none() {
            app.add_resource(ScreenSize::default());
        }
        if app.world.get_resource::<Camera2DSyncScratch>().is_none() {
            app.add_resource(Camera2DSyncScratch::default());
        }
        if app
            .world
            .get_resource::<acacia_render::CameraSourceProviders>()
            .is_none()
        {
            app.add_resource(acacia_render::CameraSourceProviders::new());
        }
        app.world
            .resource_mut::<acacia_render::CameraSourceProviders>()
            .register(camera2d_sources_into);
        if app.world.get_resource::<ParallaxOffsetScratch>().is_none() {
            app.add_resource(ParallaxOffsetScratch::default());
        }
        if app.world.get_resource::<VisibilityBitset2D>().is_none() {
            app.add_resource(VisibilityBitset2D::new());
        }
        #[cfg(feature = "lighting-2d")]
        {
            // Default viewport resource so the light2d viewport system can update it
            // via ResMut without needing insert-if-absent logic. When Light2DActive is
            // absent the system is a no-op and this resource is never meaningfully read.
            if app.world.get_resource::<Light2DViewport>().is_none() {
                app.add_resource(Light2DViewport::default());
            }
        }

        // Ensure AssetServer exists and register the sprite loaders so cache
        // files emitted by the importer can be loaded into runtime handles.
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(SpriteLoader);
            server.register_loader(TextureAtlasLoader);
            server.register_loader(AnimationClip2DLoader);
        }

        #[cfg(feature = "ui-integration")]
        crate::ui_integration::register_ui_integration(app);

        // Animator2D tick + parallax offset run in `Update` (they only write
        // their own components — no cross-system hazards).
        app.schedule
            .add_system_to_set(Phase::Update, "Animator2DTick", animator2d_tick_system);
        app.add_exclusive_system(Phase::Update, parallax_offset_system);

        // Camera2D → Camera3D projection sync (data flow only; the 3D renderer
        // consumes the resulting Camera3D component as normal).
        app.add_exclusive_system_to_set(
            Phase::PreRender,
            "Camera2DSync",
            sync_camera2d_projection_system,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "PropagateTransforms", "Camera2DSync");

        #[cfg(feature = "lighting-2d")]
        {
            // Light2D viewport prep: computes the active camera's world-space AABB
            // each frame and writes it to `Light2DViewport`. Ordered before
            // `"PrepareLights2D"` in `PreRender` so the light-culling step sees
            // this frame's viewport. No-ops when `Light2DActive` is absent.
            register_light2d_viewport_system(app);
        }
    }
}

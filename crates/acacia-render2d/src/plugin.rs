//! `SpritePlugin` registers the 2D foundation + the renderer components:
//! transforms, Camera2D, sort markers, SpriteRenderer, ParallaxOffset, the
//! parallax system, the importer-emitted asset loaders, and all `.node`
//! descriptors. The animation domain (`Animator2D`, its clip loader and tick)
//! is `acacia-animation2d`'s `AnimationPlugin2D`.
//!
//! Data-only. GPU rendering is the responsibility of `RenderPlugin2D`
//! (in `crate::render_plugin`); headless / server builds skip that plugin.

use acacia_app::{App, Plugin};
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;

use crate::camera2d::{camera2d_sources_into, Camera2D, PixelsPerUnit, ScreenSize};
use crate::camera2d_serde::register_camera2d_descriptor;
#[cfg(feature = "lighting-2d")]
use crate::light2d_viewport::register_light2d_viewport_system;
use crate::loader::SpriteLoader;
use crate::parallax::{parallax_offset_system, ParallaxOffset, ParallaxOffsetScratch};
use crate::renderer::SpriteRenderer;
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
        app.world
            .register_enableable_component::<Camera2D>("Camera2D");
        app.world.register_component::<YSort>("YSort");
        app.world
            .register_component::<IsometricSort>("IsometricSort");
        app.world
            .register_enableable_component::<ParallaxLayer>("ParallaxLayer");
        app.world
            .register_component::<ParallaxOffset>("ParallaxOffset");
        app.world
            .register_enableable_component::<SpriteRenderer>("SpriteRenderer");

        // Node-file descriptor registration (silently no-op when the
        // NodeComponentRegistry resource isn't present — e.g., headless tests
        // that don't need .node round-trip).
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_camera2d_descriptor(registry);
            register_ysort_descriptor(registry);
            register_isometric_sort_descriptor(registry);
            register_parallax_layer_descriptor(registry);
            register_sprite_renderer_descriptor(registry);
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
        // Ensure AssetServer exists and register the sprite loaders so cache
        // files emitted by the importer can be loaded into runtime handles.
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(SpriteLoader);
            crate::register_texture_atlas_data_loaders(server);
        }

        #[cfg(feature = "ui-integration")]
        crate::ui_integration::register_ui_integration(app);

        // Parallax offset runs in `Update` (it only writes its own component
        // — no cross-system hazards).
        app.add_exclusive_system(Phase::Update, parallax_offset_system);

        #[cfg(feature = "lighting-2d")]
        {
            // Light2D viewport prep: computes the active camera's world-space AABB
            // each frame and writes it to `acacia-light2d`'s `LightViewport2D`.
            // The system lives here because `Camera2D` does; `LightPlugin2D`
            // owns the resource itself. Ordered before `"PrepareLights2D"` in
            // `PreRender` so the light-culling step sees this frame's viewport.
            // No-ops when `LightActive2D` is absent.
            register_light2d_viewport_system(app);
        }
    }
}

//! `SpritePlugin` registers the 2D foundation + the renderer components:
//! transforms, Camera2D, sort markers, SpriteRenderer, ParallaxOffset, the
//! parallax system, the importer-emitted asset loaders, and all `.node`
//! descriptors. The animation domain (`SpriteAnimator`, its clip loader and tick)
//! is `acacia-animation2d`'s `AnimationPlugin2D`.
//!
//! Data-only. GPU rendering is the responsibility of `RenderPlugin2D`
//! (in `crate::render_plugin`); headless / server builds skip that plugin.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;

use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize};
use crate::camera2d_serde::register_camera_2d_descriptor;
#[cfg(feature = "lighting-2d")]
use crate::light2d_viewport::register_light2d_viewport_system;
use crate::loader::SpriteLoader;
use crate::parallax::{ParallaxOffset, ParallaxOffsetScratch, ParallaxPhase, parallax_offset_system};
use crate::renderer::SpriteRenderer;
use crate::sort::{IsometricProjection, IsometricSort, ParallaxLayer, YSort};
use crate::sort_serde::{
    register_isometric_sort_descriptor, register_parallax_layer_descriptor, register_ysort_descriptor,
};
use crate::sorting_group::SortingGroup;
use crate::sorting_group_serde::register_sorting_group_descriptor;
use crate::sprite_mask::SpriteMask;
use crate::sprite_mask_serde::register_sprite_mask_descriptor;
use crate::sprite_renderer_serde::register_sprite_renderer_descriptor;
use crate::visibility::VisibilityBitset2D;
#[cfg(feature = "render")]
use acacia_render::SortLayers;

pub struct SpritePlugin;

impl Plugin for SpritePlugin {
    fn build(&self, app: &mut App) {
        acacia_render::render_texture_asset::register_render_texture_assets::<Camera2D>(app);
        // ECS component registration. Every component here is plain data
        // (asset handles are shared, not owned), so each is copied by a clone
        // and a node carrying them can be cloned.
        app.world.register_component::<Transform2D>("Transform2D");
        app.world.register_component::<WorldTransform2D>("WorldTransform2D");
        app.world.register_component::<Camera2D>("Camera2D");
        crate::camera_viewports::register(app);
        app.world.register_component::<YSort>("YSort");
        app.world.register_component::<IsometricSort>("IsometricSort");
        app.world.register_component::<ParallaxLayer>("ParallaxLayer");
        app.world.register_component::<ParallaxOffset>("ParallaxOffset");
        app.world.register_component::<ParallaxPhase>("ParallaxPhase");
        app.world.register_component::<SpriteRenderer>("SpriteRenderer");
        app.world.register_component::<SortingGroup>("SortingGroup");
        app.world.register_component::<SpriteMask>("SpriteMask");

        // Node-file descriptor registration (silently no-op when the
        // NodeComponentRegistry resource isn't present — e.g., headless tests
        // that don't need .node round-trip).
        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_camera_2d_descriptor(&mut registry);
            register_ysort_descriptor(&mut registry);
            register_isometric_sort_descriptor(&mut registry);
            register_parallax_layer_descriptor(&mut registry);
            register_sprite_renderer_descriptor(&mut registry);
            register_sorting_group_descriptor(&mut registry);
            register_sprite_mask_descriptor(&mut registry);
        }

        // Resource defaults.
        if app.world.get_resource::<SortLayers>().is_none() {
            app.add_resource(SortLayers::defaults());
        }
        if app.world.get_resource::<IsometricProjection>().is_none() {
            app.add_resource(IsometricProjection::default());
        }
        if app.world.get_resource::<PixelsPerUnit>().is_none() {
            app.add_resource(PixelsPerUnit::default());
        }
        if app.world.get_resource::<ScreenSize>().is_none() {
            app.add_resource(ScreenSize::default());
        }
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
            let mut server = app.world.resource_mut::<AssetServer>();
            server.register_loader(SpriteLoader);
            crate::register_texture_atlas_data_loaders(&mut server);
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

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;

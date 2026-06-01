//! `SpritePlugin` registers the 2D foundation + the renderer components:
//! transforms, Camera2D, sort markers, SpriteRenderer2D, AnimatedSpritePlayer,
//! ParallaxOffset, the animator/parallax systems, the importer-emitted asset
//! loaders, and all `.node` descriptors.
//!
//! Data-only. GPU rendering is the responsibility of `SpriteRenderPlugin`
//! (in `crate::render_plugin`); headless / server builds skip that plugin.

use acacia_app::{App, Plugin};
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::Phase;
use acacia_light2d::Light2DViewport;
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;

use crate::animated_sprite_player_serde::register_animated_sprite_player_descriptor;
use crate::animation::{animated_sprite_tick_system, AnimatedSpritePlayer};
use crate::camera2d::{sync_camera2d_projection_system, Camera2D, PixelsPerUnit, ScreenSize};
use crate::camera2d_serde::register_camera2d_descriptor;
use crate::light2d_viewport::register_light2d_viewport_system;
use crate::loader::{SpriteAnimationLoader, SpriteLoader, TextureAtlasLoader};
use crate::parallax::{parallax_offset_system, ParallaxOffset};
use crate::renderer::SpriteRenderer2D;
use crate::sort::{IsometricProjection, IsometricSort, ParallaxLayer, SortLayers, YSort};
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
        app.world
            .register_component::<AnimatedSpritePlayer>("AnimatedSpritePlayer2D");

        // Node-file descriptor registration (silently no-op when the
        // NodeComponentRegistry resource isn't present — e.g., headless tests
        // that don't need .node round-trip).
        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_camera2d_descriptor(&mut registry);
            register_ysort_descriptor(&mut registry);
            register_isometric_sort_descriptor(&mut registry);
            register_parallax_layer_descriptor(&mut registry);
            register_sprite_renderer_descriptor(&mut registry);
            register_animated_sprite_player_descriptor(&mut registry);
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
        if app.world.get_resource::<VisibilityBitset2D>().is_none() {
            app.add_resource(VisibilityBitset2D::new());
        }
        // Default viewport resource so the light2d viewport system can update it
        // via ResMut without needing insert-if-absent logic. When Light2DActive is
        // absent the system is a no-op and this resource is never meaningfully read.
        if app.world.get_resource::<Light2DViewport>().is_none() {
            app.add_resource(Light2DViewport::default());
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
            server.register_loader(SpriteAnimationLoader);
        }

        // Animator tick + parallax offset run in `Update` (they only write
        // their own components — no cross-system hazards).
        app.schedule.add_system_to_set(
            Phase::Update,
            "AnimatedSpriteTick",
            animated_sprite_tick_system,
        );
        app.add_exclusive_system(Phase::Update, parallax_offset_system);

        // 2D transform propagation runs as an exclusive system in `PreRender`,
        // mirroring the 3D side. Disjoint archetypes ⇒ no conflict with 3D.
        app.add_exclusive_system(Phase::PreRender, |world| {
            world.propagate_transforms_2d();
        });

        // Camera2D → Camera3D projection sync (data flow only; the 3D renderer
        // consumes the resulting Camera3D component as normal).
        app.add_exclusive_system(Phase::PreRender, sync_camera2d_projection_system);

        // Light2D viewport prep: computes the active camera's world-space AABB
        // each frame and writes it to `Light2DViewport`. Ordered before
        // `"PrepareLights2D"` in `PreRender` so the light-culling step sees
        // this frame's viewport. No-ops when `Light2DActive` is absent.
        register_light2d_viewport_system(app);
    }
}

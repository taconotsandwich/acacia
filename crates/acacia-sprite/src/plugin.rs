//! `SpritePlugin` registers the 2D foundation: transform components, the
//! transform propagation system, the Camera2D projection-sync system, and the
//! supporting resources (`SortLayers`, `PixelsPerUnit`, `ScreenSize`,
//! `VisibilityBitset2D`).
//!
//! Rendering (sprite batcher, frustum culling, sort key encoding, shaders)
//! lands with the `2d/sprite` branch.

use acacia_app::{App, Plugin};
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::Phase;
use acacia_loader::AssetServer;

use crate::camera2d::{sync_camera2d_projection_system, Camera2D, PixelsPerUnit, ScreenSize};
use crate::loader::{SpriteAnimationLoader, SpriteLoader, TextureAtlasLoader};
use crate::sort::{IsometricSort, ParallaxLayer, SortLayers, YSort};
use crate::visibility::VisibilityBitset2D;

pub struct SpritePlugin;

impl Plugin for SpritePlugin {
    fn build(&self, app: &mut App) {
        // 2D transform + camera + sort components.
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

        // Resources with defaults matching the pinned 2D conventions.
        if app.world.get_resource::<SortLayers>().is_none() {
            app.add_resource(SortLayers::defaults());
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

        // Propagation runs as an exclusive system in `PreRender`, mirroring
        // how the 3D propagation is invoked. Both operate on disjoint
        // archetypes and can thus run concurrently.
        app.add_exclusive_system(Phase::PreRender, |world| {
            world.propagate_transforms_2d();
        });

        // Camera2D -> Camera projection sync (data flow only; the 3D renderer
        // consumes the resulting Camera component as normal).
        app.add_exclusive_system(Phase::PreRender, sync_camera2d_projection_system);
    }
}

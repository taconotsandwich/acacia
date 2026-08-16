//! `TilemapPlugin` — registers the data half of the tilemap subsystem:
//! component, node descriptor, asset loaders, and tile-data hydration system.
//!
//! Data-only. GPU rendering is the responsibility of
//! [`TilemapRenderPlugin`](crate::render_plugin::TilemapRenderPlugin);
//! headless / server builds skip that plugin.

use acacia_app::{App, Plugin};
#[cfg(feature = "physics-2d")]
use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(feature = "physics-2d")]
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;
#[cfg(feature = "physics-2d")]
use acacia_physics2d::{Collider2D, Rigidbody2D};

#[cfg(feature = "physics-2d")]
use crate::collision::{
    generate_tilemap_colliders_system, TilemapColliderChild, TilemapColliderState,
};
use crate::hydration::{hydrate_tilemap_tiles_system, TilemapHydrationState};
use crate::loader::TilesetLoader;
use crate::tile_data::TileDataLoader;
use crate::tilemap::Tilemap2D;
use crate::tilemap_animation::{tilemap_animator_tick_system, TilemapAnimator};
use crate::tilemap_animation_loader::TilemapAnimationClipLoader;
use crate::tilemap_animation_serde::register_tilemap_animator_descriptor;
use crate::tilemap_serde::register_tilemap_descriptor;

pub struct TilemapPlugin;

impl Plugin for TilemapPlugin {
    fn build(&self, app: &mut App) {
        // ECS component registration.
        app.world.register_component::<Tilemap2D>("Tilemap2D");
        app.world
            .register_component::<TilemapAnimator>("TilemapAnimator");
        app.world
            .register_component::<TilemapHydrationState>("TilemapHydrationState");

        // Physics collider generation is gated behind the `physics-2d` feature:
        // it only compiles when both the 2D rendering and 2D physics engine
        // packages are enabled. Register the collider bookkeeping components,
        // the physics components, and the transform + hierarchy components the
        // collision-generation system spawns onto child entities.
        // `register_component` is idempotent, so this plays nicely when
        // `PhysicsPlugin2D` is also installed (which is the normal case).
        #[cfg(feature = "physics-2d")]
        {
            app.world
                .register_component::<TilemapColliderState>("TilemapColliderState");
            app.world
                .register_component::<TilemapColliderChild>("TilemapColliderChild");
            app.world.register_component::<Rigidbody2D>("Rigidbody2D");
            app.world.register_component::<Collider2D>("Collider2D");
            app.world
                .register_component::<LocalTransform2D>("LocalTransform2D");
            app.world
                .register_component::<GlobalTransform2D>("GlobalTransform2D");
            app.world.register_component::<Parent>("Parent");
            app.world.register_component::<Children>("Children");
        }

        // Node-file descriptor registration (silently no-op when the
        // `NodeComponentRegistry` resource isn't present — mirrors the sprite
        // pattern for headless tests that skip node-file round trips).
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_tilemap_descriptor(registry);
            register_tilemap_animator_descriptor(registry);
        }

        // Ensure AssetServer exists and register the tilemap loaders so the
        // importer pipeline's baked `.acaciadata` tileset, tile-grid, and
        // animation payloads can be loaded into runtime handles.
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let server = app.world.resource_mut::<AssetServer>();
            acacia_render2d::register_texture_atlas_data_loaders(server);
            server.register_loader(TilesetLoader);
            server.register_loader(TileDataLoader);
            server.register_loader(TilemapAnimationClipLoader);
        }

        app.schedule.add_system_to_set(
            Phase::Update,
            "TilemapAnimatorTick",
            tilemap_animator_tick_system,
        );

        // Hydration runs in `PreRender` next to the 2D transform propagation
        // and camera-projection sync; the prepared frame for the tilemap
        // render feature reads `Tilemap2D.tiles` after this system has filled
        // it in from the loaded `TileData` asset.
        app.add_exclusive_system(Phase::PreRender, hydrate_tilemap_tiles_system);
        // Collision generation runs after hydration in the same phase: it
        // reads the now-populated `Tilemap2D.tiles` and emits child
        // `Collider2D` entities for tilemaps carrying a `Rigidbody2D`. The
        // generated colliders become visible to the physics step on the
        // following frame's `FixedUpdate` — acceptable for static level
        // geometry. Only scheduled when the `physics-2d` feature brings in
        // `acacia-physics2d`.
        #[cfg(feature = "physics-2d")]
        app.add_exclusive_system(Phase::PreRender, generate_tilemap_colliders_system);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::ComponentTypeId;
    use acacia_node::NodeComponentRegistry;

    #[test]
    fn plugin_registers_tilemap_component() {
        let mut app = App::new();
        app.add_plugin(TilemapPlugin);
        // World must know about the Tilemap2D component type after the plugin
        // runs — `register_component` is idempotent and recording it in the
        // type registry is the contract every component plugin satisfies.
        let registry = app.world.component_registry();
        assert!(registry.get(ComponentTypeId::of::<Tilemap2D>()).is_some());
        assert!(registry
            .get(ComponentTypeId::of::<TilemapAnimator>())
            .is_some());
    }

    #[test]
    fn plugin_creates_asset_server_when_missing() {
        let mut app = App::new();
        app.add_plugin(TilemapPlugin);
        // AssetServer must be present after install; loader registration
        // itself is exercised by per-loader tests in their own modules.
        assert!(app.world.get_resource::<AssetServer>().is_some());
    }

    #[test]
    fn plugin_registers_node_descriptor_when_registry_present() {
        let mut app = App::new();
        app.add_resource(NodeComponentRegistry::new());
        app.add_plugin(TilemapPlugin);
        let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
        assert!(registry.get_by_name("Tilemap2D").is_some());
        assert!(registry.get_by_name("TilemapAnimator").is_some());
    }

    #[test]
    fn plugin_does_not_require_node_registry() {
        // Without NodeComponentRegistry the plugin must still install
        // cleanly — headless tests rely on this no-op path.
        let mut app = App::new();
        app.add_plugin(TilemapPlugin);
        assert!(app.world.get_resource::<NodeComponentRegistry>().is_none());
    }
}

//! `TilemapPlugin3D`: the data half of Tilemap3D, with the component, its
//! node descriptor, the tileset, tile-mesh and tile-data loaders and the
//! hydration. With `physics-3d` it generates chunk colliders; with
//! `navigation-3d` it maintains `NavMeshSource3D` on active tilemaps.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
#[cfg(feature = "physics-3d")]
use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(feature = "physics-3d")]
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;
#[cfg(feature = "physics-3d")]
use acacia_physics3d::{Collider3D, Rigidbody3D};

#[cfg(feature = "physics-3d")]
use super::collision::{
    ChunkColliderChild, ChunkColliderState, GENERATE_TILEMAP3D_COLLIDERS_SET, generate_tilemap_3d_colliders_system,
};
use super::hydration::{Tilemap3DHydrationState, hydrate_tilemap_3d_cells_system};
#[cfg(feature = "navigation-3d")]
use super::navigation::{
    GENERATE_TILEMAP3D_NAVIGATION_SET, register_components as register_navigation_components,
    tilemap_3d_navigation_sources_system,
};
use super::scene_tiles::{
    TilemapSceneTileChild3D, TilemapSceneTileState3D, register_scene_tile_observer, sync_tilemap_3d_scene_tiles_system,
};
use super::serde::register_tilemap_3d_descriptor;
use super::tile_data::TileData3DLoader;
use super::tilemap::Tilemap3D;
use super::tileset_loader::Tileset3DLoader;

/// The `PreRender` set that copies loaded tile data into each tilemap.
pub const HYDRATE_TILEMAP3D_SET: &str = "HydrateTilemap3D";

/// The `PreRender` set that spawns and removes the node instances of scene
/// tiles, after hydration and before transforms propagate.
pub const SYNC_TILEMAP3D_SCENE_TILES_SET: &str = "SyncTilemap3DSceneTiles";

pub struct TilemapPlugin3D;

impl Plugin for TilemapPlugin3D {
    fn build(&self, app: &mut App) {
        app.world.register_component::<Tilemap3D>("Tilemap3D");
        app.world
            .register_component::<Tilemap3DHydrationState>("Tilemap3DHydrationState");

        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_tilemap_3d_descriptor(&mut registry);
        }

        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(Tileset3DLoader);
        server.register_loader(TileData3DLoader);
        // Nothing else on a dedicated server loads the meshes a tileset names.
        server.register_loader(acacia_mesh::MeshLoader);

        app.add_exclusive_system_to_set(Phase::PreRender, HYDRATE_TILEMAP3D_SET, hydrate_tilemap_3d_cells_system);

        app.world
            .register_component::<TilemapSceneTileChild3D>("TilemapSceneTileChild3D");
        app.world
            .register_component::<TilemapSceneTileState3D>("TilemapSceneTileState3D");
        register_scene_tile_observer(&mut app.world);
        app.add_exclusive_system_to_set(
            Phase::PreRender,
            SYNC_TILEMAP3D_SCENE_TILES_SET,
            sync_tilemap_3d_scene_tiles_system,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, HYDRATE_TILEMAP3D_SET, SYNC_TILEMAP3D_SCENE_TILES_SET);
        app.schedule
            .configure_set_order(Phase::PreRender, SYNC_TILEMAP3D_SCENE_TILES_SET, "PropagateTransforms");

        // The colliders reach the physics step in the next frame's
        // `FixedUpdate`, as with Tilemap2D. `register_component` is
        // idempotent, so `PhysicsPlugin3D` may register these too.
        #[cfg(feature = "physics-3d")]
        {
            let world = &mut app.world;
            world.register_component::<ChunkColliderState>("ChunkColliderState");
            world.register_component::<ChunkColliderChild>("ChunkColliderChild");
            world.register_component::<Rigidbody3D>("Rigidbody3D");
            world.register_component::<Collider3D>("Collider3D");
            world.register_component::<Transform3D>("Transform3D");
            world.register_component::<WorldTransform3D>("WorldTransform3D");
            world.register_component::<Parent>("Parent");
            world.register_component::<Children>("Children");
            app.add_exclusive_system_to_set(
                Phase::PreRender,
                GENERATE_TILEMAP3D_COLLIDERS_SET,
                generate_tilemap_3d_colliders_system,
            );
            app.schedule.configure_set_order(
                Phase::PreRender,
                HYDRATE_TILEMAP3D_SET,
                GENERATE_TILEMAP3D_COLLIDERS_SET,
            );
        }

        #[cfg(feature = "navigation-3d")]
        {
            register_navigation_components(&mut app.world);
            app.add_exclusive_system_to_set(
                Phase::PreRender,
                GENERATE_TILEMAP3D_NAVIGATION_SET,
                tilemap_3d_navigation_sources_system,
            );
            app.schedule.configure_set_order(
                Phase::PreRender,
                HYDRATE_TILEMAP3D_SET,
                GENERATE_TILEMAP3D_NAVIGATION_SET,
            );
            app.schedule.configure_set_order(
                Phase::PreRender,
                GENERATE_TILEMAP3D_NAVIGATION_SET,
                acacia_navigation3d::engine::CHECK_EMPTY_NAV_SURFACES_3D_SET,
            );
        }
    }
}

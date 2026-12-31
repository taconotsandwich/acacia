//! `TilemapPlugin2D` — registers the data half of the tilemap subsystem:
//! component, node descriptor, asset loaders, and tile-data hydration system.
//!
//! Data-only. GPU rendering is the responsibility of
//! [`TilemapRenderPlugin2D`](crate::render_plugin::TilemapRenderPlugin2D);
//! headless / server builds skip that plugin.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
#[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
#[cfg(feature = "lighting-2d")]
use acacia_light2d::ShadowCaster;
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;
#[cfg(feature = "physics-2d")]
use acacia_physics2d::{Collider2D, Rigidbody2D};

#[cfg(feature = "physics-2d")]
use crate::collision::{TilemapColliderChild, TilemapColliderState, generate_tilemap_2d_colliders_system};
use crate::hydration::{TilemapHydrationState, hydrate_tilemap_2d_tiles_system};
use crate::loader::Tileset2DLoader;
#[cfg(feature = "lighting-2d")]
use crate::occluder::{TilemapOccluderChild, TilemapOccluderState, generate_tilemap_2d_occluders_system};
use crate::scene_tiles::{
    TilemapSceneTileChild2D, TilemapSceneTileState2D, register_scene_tile_observer, sync_tilemap_2d_scene_tiles_system,
};
use crate::tile_data::TileData2DLoader;
use crate::tilemap::Tilemap2D;
use crate::tilemap_animation::{TilemapAnimator, tilemap_animator_tick_system};
use crate::tilemap_animation_loader::TilemapAnimationClipLoader;
use crate::tilemap_animation_serde::register_tilemap_animator_descriptor;
use crate::tilemap_serde::register_tilemap_2d_descriptor;

const HYDRATE_TILEMAP_2D_SET: &str = "HydrateTilemap2D";
#[cfg(feature = "lighting-2d")]
const GENERATE_TILEMAP_2D_OCCLUDERS_SET: &str = "GenerateTilemap2DOccluders";
/// The `PreRender` set of [`sync_tilemap_2d_scene_tiles_system`]: after
/// tile-data hydration and before `PropagateTransforms`, so an instance has
/// its world transform in the frame it spawns.
pub const SYNC_TILEMAP2D_SCENE_TILES_SET: &str = "SyncTilemap2DSceneTiles";

pub struct TilemapPlugin2D;

impl Plugin for TilemapPlugin2D {
    fn build(&self, app: &mut App) {
        // ECS component registration.
        app.world.register_component::<Tilemap2D>("Tilemap2D");
        app.world.register_component::<TilemapAnimator>("TilemapAnimator");
        app.world
            .register_component::<TilemapHydrationState>("TilemapHydrationState");

        app.world
            .register_component::<TilemapSceneTileState2D>("TilemapSceneTileState2D");
        app.world
            .register_component::<TilemapSceneTileChild2D>("TilemapSceneTileChild2D");
        register_scene_tile_observer(&mut app.world);

        #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
        {
            app.world.register_component::<Transform2D>("Transform2D");
            app.world.register_component::<WorldTransform2D>("WorldTransform2D");
            app.world.register_component::<Parent>("Parent");
            app.world.register_component::<Children>("Children");
        }

        #[cfg(feature = "physics-2d")]
        {
            app.world
                .register_component::<TilemapColliderState>("TilemapColliderState");
            app.world
                .register_component::<TilemapColliderChild>("TilemapColliderChild");
            app.world.register_component::<Rigidbody2D>("Rigidbody2D");
            app.world.register_component::<Collider2D>("Collider2D");
        }

        #[cfg(feature = "lighting-2d")]
        {
            app.world
                .register_component::<TilemapOccluderState>("TilemapOccluderState");
            app.world
                .register_component::<TilemapOccluderChild>("TilemapOccluderChild");
            app.world.register_component::<ShadowCaster>("ShadowCaster");
        }

        #[cfg(feature = "navigation-2d")]
        crate::navigation::register_components(&mut app.world);

        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_tilemap_2d_descriptor(&mut registry);
            register_tilemap_animator_descriptor(&mut registry);
        }

        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let mut server = app.world.resource_mut::<AssetServer>();
            acacia_render2d::register_texture_atlas_data_loaders(&mut server);
            server.register_loader(Tileset2DLoader);
            server.register_loader(TileData2DLoader);
            server.register_loader(TilemapAnimationClipLoader);
        }

        app.schedule
            .add_system_to_set(Phase::Update, "TilemapAnimatorTick", tilemap_animator_tick_system);

        app.add_exclusive_system_to_set(
            Phase::PreRender,
            HYDRATE_TILEMAP_2D_SET,
            hydrate_tilemap_2d_tiles_system,
        );
        app.add_exclusive_system_to_set(
            Phase::PreRender,
            SYNC_TILEMAP2D_SCENE_TILES_SET,
            sync_tilemap_2d_scene_tiles_system,
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            HYDRATE_TILEMAP_2D_SET,
            SYNC_TILEMAP2D_SCENE_TILES_SET,
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            SYNC_TILEMAP2D_SCENE_TILES_SET,
            "PropagateTransforms",
        );
        #[cfg(feature = "physics-2d")]
        app.add_exclusive_system(Phase::PreRender, generate_tilemap_2d_colliders_system);
        #[cfg(feature = "lighting-2d")]
        {
            app.add_exclusive_system_to_set(
                Phase::PreRender,
                GENERATE_TILEMAP_2D_OCCLUDERS_SET,
                generate_tilemap_2d_occluders_system,
            );
            app.schedule.configure_set_order(
                Phase::PreRender,
                HYDRATE_TILEMAP_2D_SET,
                GENERATE_TILEMAP_2D_OCCLUDERS_SET,
            );
            app.schedule.configure_set_order(
                Phase::PreRender,
                GENERATE_TILEMAP_2D_OCCLUDERS_SET,
                "PropagateTransforms",
            );
        }
        #[cfg(feature = "navigation-2d")]
        app.add_exclusive_system(Phase::PreRender, crate::navigation::tilemap_navigation_sources_system);
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;

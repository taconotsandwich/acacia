//! `TilemapPlugin3D`: the data half of Tilemap3D, with the component, its
//! node descriptor, the tileset and tile-data loaders and the hydration.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;

use super::hydration::{hydrate_tilemap3d_cells_system, Tilemap3DHydrationState};
use super::serde::register_tilemap3d_descriptor;
use super::tile_data::TileData3DLoader;
use super::tilemap::Tilemap3D;
use super::tileset_loader::Tileset3DLoader;

/// The `PreRender` set that copies loaded tile data into each tilemap.
pub const HYDRATE_TILEMAP3D_SET: &str = "HydrateTilemap3D";

pub struct TilemapPlugin3D;

impl Plugin for TilemapPlugin3D {
    fn build(&self, app: &mut App) {
        app.world.register_component::<Tilemap3D>("Tilemap3D");
        app.world
            .register_component::<Tilemap3DHydrationState>("Tilemap3DHydrationState");

        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_tilemap3d_descriptor(registry);
        }

        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(Tileset3DLoader);
        server.register_loader(TileData3DLoader);

        app.add_exclusive_system_to_set(
            Phase::PreRender,
            HYDRATE_TILEMAP3D_SET,
            hydrate_tilemap3d_cells_system,
        );
    }
}

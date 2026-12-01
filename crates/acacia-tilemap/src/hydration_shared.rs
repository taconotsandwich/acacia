//! Shared cell-data hydration helper for 2D and 3D tilemap components.

use acacia_core::{Asset, AssetId, ComponentTypeId, Entity};
use acacia_ecs::Component;
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, Handle};

/// Tilemap component whose runtime cell storage hydrates from a separate
/// [`Asset`] once that asset finishes loading.
pub(crate) trait HydratableTilemap: Component + Clone {
    type Marker: Component;
    type Data: Asset;

    fn tile_data_handle(&self) -> &Handle<Self::Data>;
    fn marker_tile_data(marker: &Self::Marker) -> AssetId;
    fn make_marker(tile_data: AssetId) -> Self::Marker;
    fn matches_tile_data(&self, data: &Self::Data) -> bool;
    fn apply_tile_data(&mut self, data: &Self::Data);
}

/// Applies loaded cell data assets to every unhydrated entity carrying `M`,
/// recording `M::Marker` so subsequent frames leave runtime cell edits intact.
pub(crate) fn hydrate_tilemaps<M: HydratableTilemap>(world: &mut World) {
    let tilemap_tid = ComponentTypeId::of::<M>();
    let hydration_tid = ComponentTypeId::of::<M::Marker>();

    let mut candidates: Vec<(Entity, Handle<M::Data>)> = Vec::new();
    for table in world.archetypes().tables() {
        if !table.has_component(tilemap_tid) {
            continue;
        }
        for (_, entity) in table.rows() {
            let Some(tilemap) = world.get_component::<M>(entity) else {
                continue;
            };
            let tile_data = tilemap.tile_data_handle().id();
            if tile_data == AssetId::NIL {
                continue;
            }
            if table.has_component(hydration_tid)
                && world
                    .get_component::<M::Marker>(entity)
                    .is_some_and(|state| M::marker_tile_data(&state) == tile_data)
            {
                continue;
            }
            candidates.push((entity, tilemap.tile_data_handle().clone()));
        }
    }

    for (entity, handle) in candidates {
        let server = world.get_resource::<AssetServer>();
        let handle = AssetServer::canonical_handle(server.as_deref(), &handle);
        drop(server);
        let Some(loaded) = handle.get() else {
            continue;
        };
        let Some(tilemap_ref) = world.get_component::<M>(entity) else {
            continue;
        };
        let marker = M::make_marker(handle.id());
        if tilemap_ref.matches_tile_data(&loaded) {
            drop(tilemap_ref);
            world.add_component(entity, marker);
            continue;
        }
        // Clone the component, drop the read borrow, then mutate and reinsert
        // (mirrors `sync_camera2d_projection_system`).
        let mut updated = tilemap_ref.clone();
        drop(tilemap_ref);
        updated.apply_tile_data(&loaded);
        world.add_component(entity, updated);
        world.add_component(entity, marker);
    }
}

use super::*;

fn spawn_active_tile(world: &mut World, terrain: Entity) -> Entity {
    let handle = Handle::<TerrainTileData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, build_tile(4, HeightmapFormat::R16Unorm));
    let tile = world.spawn();
    world.add_component(
        tile,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            pending_save: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile, Parent(terrain));
    tile
}

fn has_collider(world: &World, tile: Entity) -> bool {
    world.get_component::<Collider3D>(tile).is_some() && world.get_component::<TerrainCollider>(tile).is_some()
}

#[test]
fn a_disabled_terrain_drops_its_tile_colliders_and_restores_them_on_enable() {
    let mut world = World::new();
    register_terrain_components(&mut world);
    let terrain = spawn_terrain_with_loaded_data(&mut world);
    let tile = spawn_active_tile(&mut world, terrain);
    sync_terrain_colliders_system(&mut world);
    assert!(has_collider(&world, tile));

    world.set_component_enabled::<Terrain3D>(terrain, false);
    sync_terrain_colliders_system(&mut world);
    assert!(world.get_component::<Collider3D>(tile).is_none());
    assert!(world.get_component::<TerrainCollider>(tile).is_none());

    world.set_component_enabled::<Terrain3D>(terrain, true);
    sync_terrain_colliders_system(&mut world);
    assert!(has_collider(&world, tile));
}

#[test]
fn a_disabled_terrain_consumes_a_pending_rebuild_latch() {
    let mut world = World::new();
    register_terrain_components(&mut world);
    let terrain = spawn_terrain_with_loaded_data(&mut world);
    let tile = spawn_active_tile(&mut world, terrain);
    sync_terrain_colliders_system(&mut world);
    world.set_component_enabled::<Terrain3D>(terrain, false);
    let mut latched = world.get_component::<TerrainTile>(tile).unwrap().clone();
    latched.pending_collider_rebuild = true;
    world.add_component(tile, latched);

    sync_terrain_colliders_system(&mut world);
    sync_terrain_colliders_system(&mut world);

    assert!(world.get_component::<Collider3D>(tile).is_none());
    let tile = world.get_component::<TerrainTile>(tile).unwrap();
    assert!(!tile.pending_collider_rebuild);
}

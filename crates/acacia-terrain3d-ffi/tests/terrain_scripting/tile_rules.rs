//! C# script verification of `Terrain3D.CreateTile` and `Terrain3D.UpdateTile`
//! rules on asset-listed vs unlisted cells.

use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::{AssetId, HeightmapFormat, Vector2};
use acacia_loader::Handle;
use acacia_terrain::engine::terrain3d::{
    TerrainDataFields, TerrainTileDataFields, new_terrain_data, new_terrain_tile_data, terrain_tile_data_heightmap,
};
use acacia_terrain::{HoleMask, StreamingConfig, Terrain3D, TerrainTile, TerrainTileData, TileState};
use glam::UVec2;

use super::{ProbeExports, RESOLUTION, setup_world, spawn_terrain_root};

const LISTED_CREATE_REFUSED: i32 = 1;
const UNLISTED_CREATE_OK: i32 = 2;
const LISTED_UPDATE_OK: i32 = 4;

#[test]
fn script_create_tile_refuses_listed_cell_and_update_changes_running_copy_only() {
    let (_serial, host, assembly_dll, mut world) = setup_world();
    let probe = ProbeExports::resolve(host.runtime(), &assembly_dll, "TerrainTileRulesProbe");
    let listed_tile_id = AssetId::new();
    let data = new_terrain_data(TerrainDataFields {
        grid_size: UVec2::new(2, 1),
        tile_world_size: 4.0,
        height_range: (0.0, 100.0),
        heightmap_resolution: RESOLUTION,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: RESOLUTION,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter::new(u32::MAX, u32::MAX),
        tiles: BTreeMap::from([([0, 0], listed_tile_id)]),
    });
    let terrain = spawn_terrain_root(&mut world, data, |terrain_data| {
        Terrain3D::default()
            .with_terrain_data_handle(terrain_data)
            .with_world_origin_xz(Vector2::ZERO)
            .unwrap()
            .with_streaming_config(StreamingConfig::default())
            .unwrap()
            .with_clipmap_levels(6)
            .unwrap()
            .with_clipmap_base_resolution(64)
            .unwrap()
            .with_collision_resolution(0)
            .unwrap()
    });

    // Seed a resident streamed tile at (0, 0) backed by a shared asset handle.
    let pixels = (RESOLUTION * RESOLUTION) as usize;
    let mut initial_bytes = Vec::with_capacity(pixels * 4);
    for _ in 0..pixels {
        initial_bytes.extend_from_slice(&10.0f32.to_le_bytes());
    }
    let shared_tile = Handle::<TerrainTileData>::from_loaded(
        listed_tile_id,
        Arc::new(new_terrain_tile_data(TerrainTileDataFields {
            coord: UVec2::ZERO,
            heightmap: initial_bytes,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(RESOLUTION),
            detail_density: vec![0u8; pixels],
            normal_map: Vec::new(),
        })),
    );
    let tile_00 = world.spawn();
    world.add_component(
        tile_00,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(shared_tile.clone()),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.set_parent(tile_00, terrain);

    probe.run_on(&mut world, terrain, "TerrainTileRulesProbe");

    let (flags, values, message) = probe.read::<2>();
    assert_eq!(
        flags,
        LISTED_CREATE_REFUSED | UNLISTED_CREATE_OK | LISTED_UPDATE_OK,
        "TerrainTileRulesProbe must refuse CreateTile on listed cell, allow on unlisted, and UpdateTile listed; \
         flags={flags:#05b}, error={message:?}"
    );
    assert_eq!(values[0], 25.0, "created script tile on unlisted cell (1, 0)");
    assert_eq!(values[1], 42.0, "updated running copy on listed cell (0, 0)");

    let shared_data = shared_tile.get().unwrap();
    let shared_height = f32::from_le_bytes(terrain_tile_data_heightmap(&shared_data)[0..4].try_into().unwrap());
    assert_eq!(
        shared_height, 10.0,
        "C# UpdateTile on a listed cell must not mutate the shared AssetServer tile handle"
    );
    assert!(!world.get_component::<TerrainTile>(tile_00).unwrap().scripted);
}

//! C# script verification that the hole flags of `Terrain3D.CreateTile` and
//! `Terrain3D.UpdateTile` reach the tile's hole mask texel for texel.

use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::collections::BTreeMap;

use acacia_core::{Entity, HeightmapFormat, Vector2};
use acacia_ecs::hierarchy::Children;
use acacia_ecs::world::World;
use acacia_terrain::engine::terrain3d::{TerrainDataFields, new_terrain_data, terrain_tile_data_hole_mask};
use acacia_terrain::{StreamingConfig, Terrain3D, TerrainTile};
use glam::UVec2;

use super::{ProbeExports, RESOLUTION, setup_world, spawn_terrain_root};

const PATTERN_CREATED: i32 = 1;
const ALL_HOLES_CREATED: i32 = 2;
const HOLES_CLEARED: i32 = 4;
const PATTERN_UPDATED: i32 = 8;

/// The probe's pattern: texel `index`, counted row by row, is a hole when
/// `index % 5 < 2`. No row, column or diagonal mirror maps it onto itself.
fn pattern_hole(x: u32, y: u32) -> bool {
    (y * RESOLUTION + x) % 5 < 2
}

/// The hole flags of the script tile at `coord`, row by row.
fn tile_holes(world: &World, terrain: Entity, coord: UVec2) -> Vec<bool> {
    let children = world
        .get_component::<Children>(terrain)
        .expect("the terrain has tile children");
    let data = children
        .0
        .iter()
        .find_map(|child| {
            let tile = world.get_component::<TerrainTile>(*child)?;
            (tile.coord == coord).then(|| tile.tile_data.clone())?
        })
        .expect("the script created a tile at the cell")
        .get()
        .expect("a script tile is loaded at once");
    let mask = terrain_tile_data_hole_mask(&data);
    let mut holes = Vec::new();
    for y in 0..RESOLUTION {
        for x in 0..RESOLUTION {
            holes.push(mask.is_hole(x, y).expect("the texel is inside the tile"));
        }
    }
    holes
}

#[test]
fn script_tile_holes_reach_the_hole_mask_texel_for_texel() {
    let (_serial, host, assembly_dll, mut world) = setup_world();
    let probe = ProbeExports::resolve(host.runtime(), &assembly_dll, "TerrainHolesProbe");
    let data = new_terrain_data(TerrainDataFields {
        grid_size: UVec2::new(4, 1),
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
        tiles: BTreeMap::new(),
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

    probe.run_on(&mut world, terrain, "TerrainHolesProbe");

    let (flags, _values, message) = probe.read::<1>();
    assert_eq!(
        flags,
        PATTERN_CREATED | ALL_HOLES_CREATED | HOLES_CLEARED | PATTERN_UPDATED,
        "TerrainHolesProbe must create and update its four tiles; flags={flags:#06b}, error={message:?}"
    );

    let mut pattern = Vec::new();
    for y in 0..RESOLUTION {
        for x in 0..RESOLUTION {
            pattern.push(pattern_hole(x, y));
        }
    }
    let texels = (RESOLUTION * RESOLUTION) as usize;
    assert_eq!(
        pattern.iter().filter(|hole| **hole).count(),
        7,
        "the pattern mixes holes and ground"
    );
    assert_eq!(
        tile_holes(&world, terrain, UVec2::new(0, 0)),
        pattern,
        "CreateTile with a mixed pattern"
    );
    assert_eq!(
        tile_holes(&world, terrain, UVec2::new(1, 0)),
        vec![true; texels],
        "CreateTile with every texel a hole"
    );
    assert_eq!(
        tile_holes(&world, terrain, UVec2::new(2, 0)),
        vec![false; texels],
        "UpdateTile with no texel a hole, over a tile of holes"
    );
    assert_eq!(
        tile_holes(&world, terrain, UVec2::new(3, 0)),
        pattern,
        "UpdateTile with a mixed pattern, over a tile without holes"
    );
}

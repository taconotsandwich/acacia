//! A script reads its terrain's collider material and collision filter:
//! they must be the loaded `TerrainData` values the physics sync applies to
//! every tile collider, not defaults of the managed wrapper.

use super::{ProbeExports, setup_world, spawn_terrain_root, terrain_data};
use acacia_core::Vector2;
use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use acacia_terrain::{StreamingConfig, Terrain3D};
use glam::UVec2;

const READ: i32 = 1;

#[test]
fn script_reads_its_terrains_collider_material_from_the_terrain_data() {
    let (_serial, host, assembly_dll, mut world) = setup_world();
    let probe = ProbeExports::resolve(host.runtime(), &assembly_dll, "TerrainPhysicsProbe");
    // Values unlike the defaults (1, 0, and a filter of every layer or of
    // `CollisionFilter::default()`) and exact as `f32`, so the probe can
    // report the filter's masks in its float buffer.
    use acacia_terrain::engine::terrain3d::{TerrainDataFields, new_terrain_data};
    let data = new_terrain_data(TerrainDataFields {
        grid_size: UVec2::ONE,
        tile_world_size: 4.0,
        height_range: (0.0, 100.0),
        heightmap_resolution: super::RESOLUTION,
        heightmap_format: acacia_core::HeightmapFormat::R16Unorm,
        splatmap_resolution: super::RESOLUTION,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 0.25,
        restitution: 0.5,
        collision_filter: acacia_ecs::CollisionFilter::new(0b0101, 0b0011_0000),
        tiles: std::collections::BTreeMap::new(),
    });
    let _ = terrain_data();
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

    probe.run_on(&mut world, terrain, "TerrainPhysicsProbe");

    let (flags, values, message) = probe.read::<4>();
    assert_eq!(
        flags, READ,
        "TerrainPhysicsProbe must read its node's Terrain3D; flags={flags:#04b}, error={message:?}"
    );
    assert_eq!(
        values,
        [0.25, 0.5, 5.0, 48.0],
        "Friction, Restitution and CollisionFilter must come from the loaded TerrainData"
    );
}

//! A script reads its terrain's collider material and collision groups:
//! they must be the loaded `TerrainData` values the physics sync applies to
//! every tile collider, not defaults of the managed wrapper.

use super::super::{build_and_get_paths, setup_world_with_fixture_dispatcher, shared_host};
use super::{spawn_terrain_root, terrain_data, ProbeExports};
use acacia_terrain::{StreamingConfig, Terrain3D, TerrainData};
use glam::{UVec2, Vec2};

const READ: i32 = 1;

#[test]
fn script_reads_its_terrains_collider_material_from_the_terrain_data() {
    let (assembly_dll, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly_dll);
    let probe = ProbeExports::resolve(
        shared_host().runtime(),
        &assembly_dll,
        "TerrainPhysicsProbe",
    );
    // Values unlike the managed defaults (1, 0, all layers, all layers) and
    // exact as `f32`, so the probe can report the masks in its float buffer.
    let data = TerrainData {
        friction: 0.25,
        restitution: 0.5,
        collision_groups_membership: 0b0101,
        collision_groups_filter: 0b0011_0000,
        ..terrain_data()
    };
    let terrain = spawn_terrain_root(&mut world, data, |terrain_data| Terrain3D {
        terrain_data,
        grid_size: UVec2::ONE,
        tile_world_size: 4.0,
        world_origin_xz: Vec2::ZERO,
        streaming_config: StreamingConfig::default(),
        clipmap_levels: 6,
        clipmap_base_resolution: 64,
        collision_resolution: 0,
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
        "Friction, Restitution, CollisionGroupMembership and CollisionGroupFilter must come from the loaded TerrainData"
    );
}

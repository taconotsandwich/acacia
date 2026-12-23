//! A script reads and writes its terrain's clipmap, collision and streaming
//! settings: every read must report the Rust `Terrain3D` and every write must
//! land on it.

use super::{ProbeExports, setup_world, spawn_terrain_root, terrain_data};
use acacia_ecs::world::World;
use acacia_terrain::engine::terrain3d::{set_terrain_auto_save, terrain_auto_save};
use acacia_terrain::{StreamingConfig, Terrain3D};
use glam::{UVec2, Vec2};

const READ: i32 = 1;
const WROTE: i32 = 2;
const READ_BACK: i32 = 4;

/// Settings unlike the defaults on both sides, so a managed copy of its own
/// cannot pass for the component.
fn authored_streaming() -> StreamingConfig {
    let mut streaming = StreamingConfig::default();
    streaming.load_distance = 250.0;
    streaming.hysteresis_margin = 32.0;
    streaming.memory_budget_mb = 64;
    streaming.max_concurrent_loads = 2;
    streaming.mip_streaming = false;
    streaming
}

/// The values `TerrainSettingsProbe` writes.
const WRITTEN: [f32; 8] = [3.0, 48.0, 16.0, 500.0, 16.0, 256.0, 1.0, 1.0];

/// The probe's eight settings, in its recording order, as `Terrain3D` holds them.
fn settings_of(terrain: &Terrain3D) -> [f32; 8] {
    let streaming = terrain.streaming_config();
    [
        terrain.clipmap_levels() as f32,
        terrain.clipmap_base_resolution() as f32,
        terrain.collision_resolution() as f32,
        streaming.load_distance,
        streaming.hysteresis_margin,
        streaming.memory_budget_mb as f32,
        streaming.max_concurrent_loads as f32,
        if streaming.mip_streaming { 1.0 } else { 0.0 },
    ]
}

#[test]
fn script_reads_and_writes_its_terrains_settings_on_the_native_component() {
    let (_serial, host, assembly_dll, mut world) = setup_world();
    let probe = ProbeExports::resolve(host.runtime(), &assembly_dll, "TerrainSettingsProbe");
    // A 32-texel heightmap admits the probe's 16-vertex collider.
    let data =
        acacia_terrain::engine::terrain3d::new_terrain_data(acacia_terrain::engine::terrain3d::TerrainDataFields {
            grid_size: UVec2::ONE,
            tile_world_size: 4.0,
            height_range: (0.0, 100.0),
            heightmap_resolution: 32,
            heightmap_format: acacia_core::HeightmapFormat::R16Unorm,
            splatmap_resolution: super::RESOLUTION,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
            tile_path_prefix: String::new(),
        });
    let _ = terrain_data();
    let terrain = spawn_terrain_root(&mut world, data, |terrain_data| {
        let mut terrain = Terrain3D::default()
            .with_terrain_data(terrain_data)
            .with_grid_size(UVec2::ONE)
            .with_tile_world_size(4.0)
            .with_world_origin_xz(Vec2::ZERO)
            .with_streaming_config(authored_streaming())
            .with_clipmap_levels(9)
            .with_clipmap_base_resolution(128)
            .with_collision_resolution(8);
        set_terrain_auto_save(&mut terrain, true);
        terrain
    });
    let authored = settings_of(&component(&world, terrain));

    probe.run_on(&mut world, terrain, "TerrainSettingsProbe");

    let (flags, values, message) = probe.read::<16>();
    assert_eq!(
        flags,
        READ | WROTE | READ_BACK,
        "TerrainSettingsProbe must read, write and re-read its node's Terrain3D settings; \
         flags={flags:#05b}, error={message:?}"
    );
    assert_eq!(
        values[..8],
        authored,
        "ClipmapLevels, ClipmapBaseResolution, CollisionResolution and StreamingConfig must read the Rust component"
    );
    assert_eq!(
        values[8..],
        WRITTEN,
        "a read after a write in the same callback must see the write"
    );
    let written = component(&world, terrain);
    assert_eq!(
        settings_of(&written),
        WRITTEN,
        "the script's writes must land on the Rust component"
    );
    assert!(
        terrain_auto_save(&written),
        "StreamingConfig writes must leave the editor-only auto_save flag alone"
    );
}

fn component(world: &World, terrain: acacia_core::Entity) -> Terrain3D {
    world
        .get_component::<Terrain3D>(terrain)
        .map(|terrain| terrain.clone())
        .expect("the terrain node keeps its Terrain3D")
}

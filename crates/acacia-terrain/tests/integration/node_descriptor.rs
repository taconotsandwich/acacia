//! Integration test: author a `Terrain3D` in a `[node.components.Terrain3D]`
//! TOML section, deserialise it through the registered node descriptor,
//! and verify the resulting `Terrain3D` ECS component matches.
//!
//! The streaming + collider sync systems aren't exercised here —
//! `streaming_asset_io.rs` already covers that pipeline. This test is
//! the scene-authoring entry point: prove that the descriptor produces
//! a correct `Terrain3D` component that the rest of the engine then
//! drives as normal.

use std::collections::BTreeSet;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_node::NodeComponentRegistry;
use acacia_terrain::{register_terrain_descriptor, StreamingConfig, Terrain3D};
use glam::{UVec2, Vec2};

const TERRAIN_KEYS: &[&str] = &[
    "TerrainData",
    "GridSizeX",
    "GridSizeY",
    "TileWorldSize",
    "WorldOriginX",
    "WorldOriginZ",
    "ClipmapLevels",
    "ClipmapBaseResolution",
    "CollisionResolution",
    "Streaming",
];

const STREAMING_KEYS: &[&str] = &[
    "LoadDistance",
    "HysteresisMargin",
    "MemoryBudgetMb",
    "MaxConcurrentLoads",
    "MipStreaming",
];

fn assert_exact_keys(table: &acacia_binary::Table, expected: &[&str]) {
    let actual = table.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    assert_eq!(actual, expected);
}

/// Parses the inner table value of a `[node.components.Terrain3D]` block.
/// In a real node-file load this is what `acacia_node::load_node`
/// extracts from `node.components["Terrain3D"]` and hands to the
/// descriptor's `deserialize_fn`; the test inlines that step so the
/// assertion is on the descriptor's behaviour rather than on the
/// surrounding loader plumbing.
fn parse_terrain_component_table(toml_text: &str) -> acacia_binary::Value {
    let parsed: acacia_binary::Value = toml::from_str(toml_text).expect("valid TOML");
    parsed
        .get("node")
        .and_then(|n| n.get("components"))
        .and_then(|c| c.get("Terrain3D"))
        .cloned()
        .expect("[node.components.Terrain3D] present in fixture")
}

fn fresh_world_and_registry() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    world.register_enableable_component::<Terrain3D>("Terrain3D");
    let mut registry = NodeComponentRegistry::new();
    register_terrain_descriptor(&mut registry);
    (world, registry)
}

#[test]
fn deserialise_full_terrain_node_component() {
    let data_id = AssetId::new();
    let toml_text = format!(
        r#"
[node]
name = "World Terrain"

[node.components.Terrain3D]
TerrainData = "{data_id}"
GridSizeX = 4
GridSizeY = 4
TileWorldSize = 256.0
WorldOriginX = -64.0
WorldOriginZ = 32.0
ClipmapLevels = 5
ClipmapBaseResolution = 128
CollisionResolution = 65

[node.components.Terrain3D.Streaming]
LoadDistance = 2000.0
HysteresisMargin = 256.0
MemoryBudgetMb = 768
MaxConcurrentLoads = 6
MipStreaming = false
"#
    );

    let value = parse_terrain_component_table(&toml_text);
    let authored_table = value.as_table().expect("Terrain3D value is a table");
    assert_exact_keys(authored_table, TERRAIN_KEYS);
    let authored_streaming = authored_table
        .get("Streaming")
        .and_then(acacia_binary::Value::as_table)
        .expect("Streaming value is a table");
    assert_exact_keys(authored_streaming, STREAMING_KEYS);

    let (mut world, registry) = fresh_world_and_registry();
    let entity = world.spawn();
    let descriptor = registry
        .get_by_name("Terrain3D")
        .expect("Terrain3D descriptor registered");
    (descriptor.deserialize_fn)(&mut world, entity, &value)
        .expect("descriptor accepts the spec §10 schema");

    // Tick the world so the schedule (if any) gets a chance to run —
    // the descriptor's job is done by the deserialize call above; this
    // is just a smoke check that we haven't left the world in a state
    // that breaks downstream systems.
    let _ = world.archetypes().tables(IncludeInactive).count();

    let terrain = world
        .get_component::<Terrain3D>(entity)
        .expect("Terrain3D component was attached");

    assert_eq!(terrain.terrain_data.id(), data_id);
    assert_eq!(terrain.grid_size, UVec2::new(4, 4));
    assert!((terrain.tile_world_size - 256.0).abs() < 1e-5);
    assert_eq!(terrain.world_origin_xz, Vec2::new(-64.0, 32.0));
    assert_eq!(terrain.clipmap_levels, 5);
    assert_eq!(terrain.clipmap_base_resolution, 128);
    assert_eq!(terrain.collision_resolution, 65);

    // Streaming sub-table is applied verbatim.
    assert!((terrain.streaming_config.load_distance - 2000.0).abs() < 1e-3);
    assert!((terrain.streaming_config.hysteresis_margin - 256.0).abs() < 1e-5);
    assert_eq!(terrain.streaming_config.memory_budget_mb, 768);
    assert_eq!(terrain.streaming_config.max_concurrent_loads, 6);
    assert!(!terrain.streaming_config.mip_streaming);

    let encoded = (descriptor
        .serialize_fn
        .as_ref()
        .expect("authoring encoder is registered"))(&world, entity)
    .expect("Terrain3D encodes")
    .expect("entity carries Terrain3D");
    let encoded_table = encoded.as_table().expect("encoded Terrain3D is a table");
    assert_exact_keys(encoded_table, TERRAIN_KEYS);
    let encoded_streaming = encoded_table
        .get("Streaming")
        .and_then(acacia_binary::Value::as_table)
        .expect("encoded Streaming value is a table");
    assert_exact_keys(encoded_streaming, STREAMING_KEYS);
    assert_eq!(encoded, value, "every authored key and value round-trips");
}

#[test]
fn deserialise_minimal_terrain_node_component_uses_defaults() {
    // Author-friendly minimal form: just the data handle + grid layout.
    // All other fields should fall through to the spec defaults.
    let data_id = AssetId::new();
    let toml_text = format!(
        r#"
[node]
name = "Minimal Terrain"

[node.components.Terrain3D]
TerrainData = "{data_id}"
GridSizeX = 2
GridSizeY = 2
TileWorldSize = 128.0
"#
    );

    let value = parse_terrain_component_table(&toml_text);

    let (mut world, registry) = fresh_world_and_registry();
    let entity = world.spawn();
    let descriptor = registry.get_by_name("Terrain3D").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &value)
        .expect("descriptor accepts the minimal schema");

    let terrain = world.get_component::<Terrain3D>(entity).unwrap();
    assert_eq!(terrain.terrain_data.id(), data_id);
    assert_eq!(terrain.grid_size, UVec2::new(2, 2));
    assert!((terrain.tile_world_size - 128.0).abs() < 1e-5);
    // Defaults:
    assert_eq!(terrain.world_origin_xz, Vec2::ZERO);
    assert_eq!(terrain.clipmap_levels, 6);
    assert_eq!(terrain.clipmap_base_resolution, 64);
    assert_eq!(terrain.collision_resolution, 0);

    // StreamingConfig defaults pulled straight from
    // `StreamingConfig::default()` (spec §6 defaults).
    let defaults = StreamingConfig::default();
    assert_eq!(terrain.streaming_config, defaults);
}

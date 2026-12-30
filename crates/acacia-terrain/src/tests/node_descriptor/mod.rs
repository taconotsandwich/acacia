use super::*;
use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_node::NodeComponent;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};
use glam::{UVec2, Vec2};

use crate::data::TerrainData;

const SCHEMA_NAME: &str = Terrain3D::COMPONENT_NAME;

/// The registry name for the streaming source now lives on the derive.
const SOURCE_SCHEMA_NAME: &str = TerrainStreamingSource::COMPONENT_NAME;

/// The `DescriptorId` and the `FieldId` of `TerrainStreamingSource`, spelled
/// out.
///
/// These UUIDs are a cross-process contract: baked node files and the managed
/// side address this component and its field by them. They are the values the
/// hand-written descriptor produced before the derive replaced it, so a change
/// to the descriptor key or the field name that would silently re-seed them
/// fails here instead of in the field.
const SOURCE_DESCRIPTOR_PIN: &str = "\
key acacia.terrain.TerrainStreamingSource
id 1f330052-746b-5fde-a4cd-639cea87a58d
";

/// A streaming source has no authored fields.
const SOURCE_DEFAULT_VALUE_PIN: &str = "\
table
";

fn fresh_world_and_registry() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainStreamingSource>("TerrainStreamingSource");
    let mut registry = NodeComponentRegistry::new();
    register_terrain_descriptor(&mut registry);
    (world, registry)
}

fn terrain_value(data_id: AssetId) -> Value {
    let mut table = Table::new();
    table.insert("TerrainData".to_string(), Value::String(data_id.to_string()));
    Value::Table(table)
}

#[test]
fn deserialize_resolves_terrain_data_through_asset_server() {
    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainStreamingSource>("TerrainStreamingSource");
    world.insert_resource(acacia_loader::AssetServer::new());
    let mut registry = NodeComponentRegistry::new();
    register_terrain_descriptor(&mut registry);

    let data_id = AssetId::new();
    let entity = world.spawn();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();

    (descriptor.deserialize_fn)(&mut world, entity, &terrain_value(data_id)).unwrap();

    let terrain = world.get_component::<Terrain3D>(entity).unwrap();
    assert_eq!(terrain.terrain_data.id(), data_id);
    assert_ne!(terrain.terrain_data.state(), AssetState::NotLoaded);
}

#[test]
fn deserialize_keeps_plain_terrain_data_handle_without_asset_server() {
    let (mut world, registry) = fresh_world_and_registry();
    let data_id = AssetId::new();
    let entity = world.spawn();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();

    (descriptor.deserialize_fn)(&mut world, entity, &terrain_value(data_id)).unwrap();

    let terrain = world.get_component::<Terrain3D>(entity).unwrap();
    assert_eq!(terrain.terrain_data.id(), data_id);
    assert_eq!(terrain.terrain_data.state(), AssetState::NotLoaded);
}

#[test]
fn deserialize_does_not_load_nil_terrain_data_through_asset_server() {
    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainStreamingSource>("TerrainStreamingSource");
    world.insert_resource(acacia_loader::AssetServer::new());
    let mut registry = NodeComponentRegistry::new();
    register_terrain_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();

    (descriptor.deserialize_fn)(&mut world, entity, &terrain_value(AssetId::NIL)).unwrap();

    let terrain = world.get_component::<Terrain3D>(entity).unwrap();
    assert_eq!(terrain.terrain_data.id(), AssetId::NIL);
    assert_eq!(terrain.terrain_data.state(), AssetState::NotLoaded);
}

#[test]
fn descriptor_round_trips() {
    let (mut world, registry) = fresh_world_and_registry();

    let data_id = AssetId::new();
    let terrain = Terrain3D {
        terrain_data: Handle::<TerrainData>::new(data_id),
        grid_size: UVec2::new(4, 8),
        tile_world_size: 256.5,
        world_origin_xz: Vec2::new(-12.5, 42.0),
        streaming_config: StreamingConfig {
            load_distance: 2_000.0,
            hysteresis_margin: 64.0,
            memory_budget_mb: 1024,
            max_concurrent_loads: 8,
            mip_streaming: false,
        },
        clipmap_levels: 5,
        clipmap_base_resolution: 128,
        collision_resolution: 33,
    };
    let entity = world.spawn();
    world.add_component(entity, terrain);

    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();

    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    let t = world.get_component::<Terrain3D>(loaded).unwrap();
    assert_eq!(t.terrain_data.id(), data_id);
    assert_eq!(t.grid_size, UVec2::ZERO);
    assert!((t.tile_world_size - 256.0).abs() < 1e-5);
    assert!((t.world_origin_xz.x - -12.5).abs() < 1e-5);
    assert!((t.world_origin_xz.y - 42.0).abs() < 1e-5);
    assert!((t.streaming_config.load_distance - 2_000.0).abs() < 1e-3);
    assert!((t.streaming_config.hysteresis_margin - 64.0).abs() < 1e-5);
    assert_eq!(t.streaming_config.memory_budget_mb, 1024);
    assert_eq!(t.streaming_config.max_concurrent_loads, 8);
    assert!(!t.streaming_config.mip_streaming);
    assert_eq!(t.clipmap_levels, 5);
    assert_eq!(t.clipmap_base_resolution, 128);
    assert_eq!(t.collision_resolution, 33);
}

#[test]
fn deserialize_with_missing_optional_fields_uses_defaults() {
    let (mut world, registry) = fresh_world_and_registry();

    let data_id = AssetId::new();
    let toml_text = format!(
        r#"
TerrainData = "{data_id}"
"#
    );
    let value: acacia_binary::Value = toml::from_str(&toml_text).expect("parse minimal TOML");

    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &value).expect("deserialize");

    let t = world.get_component::<Terrain3D>(entity).unwrap();
    assert_eq!(t.terrain_data.id(), data_id);
    assert_eq!(t.grid_size, UVec2::ZERO);
    assert!((t.tile_world_size - 256.0).abs() < 1e-5);
    // Defaults applied for fields not provided in the TOML.
    assert_eq!(t.world_origin_xz, Vec2::ZERO);
    assert_eq!(t.clipmap_levels, 6);
    assert_eq!(t.clipmap_base_resolution, 64);
    assert_eq!(t.collision_resolution, 0);
    let defaults = StreamingConfig::default();
    assert_eq!(t.streaming_config.load_distance, defaults.load_distance);
    assert_eq!(t.streaming_config.hysteresis_margin, defaults.hysteresis_margin);
    assert_eq!(t.streaming_config.memory_budget_mb, defaults.memory_budget_mb);
    assert_eq!(t.streaming_config.max_concurrent_loads, defaults.max_concurrent_loads);
}

#[test]
fn deserialize_rejects_non_table_value() {
    let (mut world, registry) = fresh_world_and_registry();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let entity = world.spawn();
    let err = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Integer(42)).unwrap_err();
    assert!(matches!(err, NodeError::ComponentDeserialize { .. }));
}

#[test]
fn deserialize_refuses_a_zero_load_cap() {
    let (mut world, registry) = fresh_world_and_registry();
    let toml_text = format!(
        r#"
TerrainData = "{}"

[Streaming]
MaxConcurrentLoads = 0
"#,
        AssetId::new()
    );
    let value: acacia_binary::Value = toml::from_str(&toml_text).expect("parse TOML");

    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let entity = world.spawn();
    let err = (descriptor.deserialize_fn)(&mut world, entity, &value).unwrap_err();
    assert!(
        matches!(&err, NodeError::ComponentDeserialize { message, .. }
            if message.contains("MaxConcurrentLoads")),
        "{err:?}"
    );
    assert!(world.get_component::<Terrain3D>(entity).is_none());
}

#[test]
fn registration_is_idempotent() {
    let mut registry = NodeComponentRegistry::new();
    register_terrain_descriptor(&mut registry);
    register_terrain_descriptor(&mut registry);
    assert!(registry.get_by_name(SCHEMA_NAME).is_some());
    assert!(registry.get_by_name(SOURCE_SCHEMA_NAME).is_some());
}

#[test]
fn streaming_source_descriptor_round_trips_marker() {
    let (mut world, registry) = fresh_world_and_registry();
    let entity = world.spawn();
    world.add_component(entity, TerrainStreamingSource {});

    let descriptor = registry.get_by_name(SOURCE_SCHEMA_NAME).unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    assert_eq!(
        world
            .get_component::<TerrainStreamingSource>(loaded)
            .map(|source| *source),
        Some(TerrainStreamingSource {})
    );
}

#[test]
fn streaming_source_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_id_report(&TerrainStreamingSource::component_descriptor()),
        SOURCE_DESCRIPTOR_PIN
    );
}

#[test]
fn streaming_source_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&TerrainStreamingSource::default_component_value()),
        SOURCE_DEFAULT_VALUE_PIN
    );
}

#[test]
fn empty_table_attaches_an_enabled_source() {
    let (mut world, registry) = fresh_world_and_registry();
    let descriptor = registry.get_by_name(SOURCE_SCHEMA_NAME).unwrap();
    let entity = world.spawn();

    (descriptor.deserialize_fn)(
        &mut world,
        entity,
        &acacia_binary::Value::Table(acacia_binary::Table::new()),
    )
    .expect("a source authored with no keys decodes");

    assert_eq!(
        world
            .get_component::<TerrainStreamingSource>(entity)
            .map(|source| *source),
        Some(TerrainStreamingSource {})
    );
}

#[test]
fn streaming_source_rejects_non_table_value() {
    let (mut world, registry) = fresh_world_and_registry();
    let descriptor = registry.get_by_name(SOURCE_SCHEMA_NAME).unwrap();
    let entity = world.spawn();

    let error = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Integer(42))
        .expect_err("a streaming source is authored as a table");

    assert!(error.to_string().contains("expected value table"));
}

#[test]
fn an_empty_table_decodes_to_the_default_terrain() {
    let (mut world, registry) = fresh_world_and_registry();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let decoded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, decoded, &Value::Table(Table::new())).unwrap();
    let default = world.spawn();
    world.add_component(default, Terrain3D::default());

    let serialize = descriptor.serialize_fn.as_ref().unwrap();
    assert_eq!(
        serialize(&world, decoded).unwrap().unwrap(),
        serialize(&world, default).unwrap().unwrap()
    );
}

#[test]
fn deserialize_refuses_removed_grid_and_tile_size_keys() {
    let (mut world, registry) = fresh_world_and_registry();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    for (key, value) in [
        ("GridSizeX", Value::Integer(4)),
        ("GridSizeY", Value::Integer(4)),
        ("TileWorldSize", Value::Float(64.0)),
    ] {
        let mut table = Table::new();
        table.insert("TerrainData".to_string(), Value::String(AssetId::new().to_string()));
        table.insert(key.to_string(), value);
        let entity = world.spawn();
        let err = (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table))
            .expect_err("removed node key must be refused as unknown");
        assert!(
            matches!(&err, NodeError::ComponentDeserialize { message, .. } if message.contains(key)),
            "expected unknown-key error mentioning {key}, got {err:?}"
        );
    }
}

#[test]
fn deserialize_refuses_removed_auto_save_key() {
    let (mut world, registry) = fresh_world_and_registry();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let toml_text = format!(
        r#"
TerrainData = "{}"

[Streaming]
AutoSave = true
"#,
        AssetId::new()
    );
    let value: acacia_binary::Value = toml::from_str(&toml_text).expect("parse TOML");
    let entity = world.spawn();
    let err = (descriptor.deserialize_fn)(&mut world, entity, &value)
        .expect_err("removed AutoSave key must be refused as unknown");
    assert!(
        matches!(&err, NodeError::ComponentDeserialize { message, .. } if message.contains("AutoSave")),
        "expected unknown-key error mentioning AutoSave, got {err:?}"
    );
}

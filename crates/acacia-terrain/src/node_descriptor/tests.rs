use super::*;
use acacia_ecs::World;

fn fresh_world_and_registry() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    world.register_component::<Terrain>("Terrain");
    world.register_component::<TerrainStreamingSource>("TerrainStreamingSource");
    let mut registry = NodeComponentRegistry::new();
    register_terrain_descriptor(&mut registry);
    (world, registry)
}

#[test]
fn descriptor_round_trips() {
    let (mut world, registry) = fresh_world_and_registry();

    let data_id = AssetId::new();
    let terrain = Terrain {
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
            auto_save: true,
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

    let t = world.get_component::<Terrain>(loaded).unwrap();
    assert_eq!(t.terrain_data.id(), data_id);
    assert_eq!(t.grid_size, UVec2::new(4, 8));
    assert!((t.tile_world_size - 256.5).abs() < 1e-5);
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
GridSizeX = 2
GridSizeY = 2
TileWorldSize = 128.0
"#
    );
    let value: acacia_binary::Value = toml::from_str(&toml_text).expect("parse minimal TOML");

    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &value).expect("deserialize");

    let t = world.get_component::<Terrain>(entity).unwrap();
    assert_eq!(t.terrain_data.id(), data_id);
    assert_eq!(t.grid_size, UVec2::new(2, 2));
    assert!((t.tile_world_size - 128.0).abs() < 1e-5);
    // Defaults applied for fields not provided in the TOML.
    assert_eq!(t.world_origin_xz, Vec2::ZERO);
    assert_eq!(t.clipmap_levels, 6);
    assert_eq!(t.clipmap_base_resolution, 64);
    assert_eq!(t.collision_resolution, 0);
    let defaults = StreamingConfig::default();
    assert_eq!(t.streaming_config.load_distance, defaults.load_distance);
    assert_eq!(
        t.streaming_config.hysteresis_margin,
        defaults.hysteresis_margin
    );
    assert_eq!(
        t.streaming_config.memory_budget_mb,
        defaults.memory_budget_mb
    );
    assert_eq!(
        t.streaming_config.max_concurrent_loads,
        defaults.max_concurrent_loads
    );
}

#[test]
fn deserialize_rejects_non_table_value() {
    let (mut world, registry) = fresh_world_and_registry();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let entity = world.spawn();
    let err = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Integer(42))
        .unwrap_err();
    assert!(matches!(err, NodeError::ComponentDeserialize { .. }));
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
fn streaming_source_descriptor_round_trips_enabled_state() {
    let (mut world, registry) = fresh_world_and_registry();
    let entity = world.spawn();
    world.add_component(entity, TerrainStreamingSource { enabled: false });

    let descriptor = registry.get_by_name(SOURCE_SCHEMA_NAME).unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

    assert_eq!(
        world
            .get_component::<TerrainStreamingSource>(loaded)
            .copied(),
        Some(TerrainStreamingSource { enabled: false })
    );
}

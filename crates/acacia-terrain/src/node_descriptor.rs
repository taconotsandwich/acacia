//! `NodeComponentDescriptor` registration for [`Terrain`].
//!
//! TOML representation (mirrors the spec's the design notes §10 node-file
//! example):
//!
//! ```toml
//! [node.components.Terrain]
//! TerrainData = "00000000-0000-0000-0000-000000000000"
//! GridSizeX = 2
//! GridSizeY = 2
//! TileWorldSize = 256.0
//! WorldOriginX = 0.0
//! WorldOriginZ = 0.0
//! ClipmapLevels = 6
//! ClipmapBaseResolution = 64
//! CollisionResolution = 0
//!
//! [node.components.Terrain.Streaming]
//! LoadDistance = 1000.0
//! HysteresisMargin = 128.0
//! MemoryBudgetMb = 512
//! MaxConcurrentLoads = 4
//! ```
//!
//! `TerrainData` is an asset reference serialised as a UUID string. All
//! other fields mirror the corresponding `Terrain` ECS component field,
//! with scalar `glam` vectors split per axis per the project convention
//! used by `sprite_renderer_serde.rs`. The nested `[Streaming]` table
//! holds the [`StreamingConfig`] sub-fields.
//!
//! Most fields are optional and fall back to the spec defaults
//! ([`StreamingConfig::default`], clipmap level 6, base resolution 64,
//! collision resolution auto). `GridSizeX`/`GridSizeY`/`TileWorldSize`
//! mirror the values stored on the referenced `[terrain]` asset header
//! and must be supplied here for the streaming + clipmap math to run
//! before the asset finishes loading — the descriptor caches them on
//! the [`Terrain`] component the same way [`crate::plugin::TerrainPlugin`]
//! tests do when spawning by hand.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use glam::{UVec2, Vec2};

use crate::components::{StreamingConfig, Terrain, TerrainStreamingSource};
use crate::data::TerrainData;

const SCHEMA_NAME: &str = "Terrain";
const DESCRIPTOR_KEY: &str = "acacia.terrain.Terrain";
const SOURCE_SCHEMA_NAME: &str = "TerrainStreamingSource";
const SOURCE_DESCRIPTOR_KEY: &str = "acacia.terrain.TerrainStreamingSource";

/// Register the [`Terrain`] component with the given
/// [`NodeComponentRegistry`] so it can be authored in `.node` TOML
/// files via `[node.components.Terrain]`.
///
/// Idempotent: a second call with the same registry is a no-op (mirrors
/// the early-out used by `register_sprite_renderer_descriptor` and the
/// other engine-side descriptors).
pub fn register_terrain_descriptor(registry: &mut NodeComponentRegistry) {
    register_terrain_streaming_source_descriptor(registry);
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<Terrain>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let t = world.get_component::<Terrain>(entity)?;
        let mut table = toml::map::Map::new();
        table.insert(
            "TerrainData".into(),
            toml::Value::String(t.terrain_data.id().to_string()),
        );
        table.insert(
            "GridSizeX".into(),
            toml::Value::Integer(t.grid_size.x as i64),
        );
        table.insert(
            "GridSizeY".into(),
            toml::Value::Integer(t.grid_size.y as i64),
        );
        table.insert(
            "TileWorldSize".into(),
            toml::Value::Float(t.tile_world_size as f64),
        );
        table.insert(
            "WorldOriginX".into(),
            toml::Value::Float(t.world_origin_xz.x as f64),
        );
        table.insert(
            "WorldOriginZ".into(),
            toml::Value::Float(t.world_origin_xz.y as f64),
        );
        table.insert(
            "ClipmapLevels".into(),
            toml::Value::Integer(t.clipmap_levels as i64),
        );
        table.insert(
            "ClipmapBaseResolution".into(),
            toml::Value::Integer(t.clipmap_base_resolution as i64),
        );
        table.insert(
            "CollisionResolution".into(),
            toml::Value::Integer(t.collision_resolution as i64),
        );

        let mut streaming = toml::map::Map::new();
        streaming.insert(
            "LoadDistance".into(),
            toml::Value::Float(t.streaming_config.load_distance as f64),
        );
        streaming.insert(
            "HysteresisMargin".into(),
            toml::Value::Float(t.streaming_config.hysteresis_margin as f64),
        );
        streaming.insert(
            "MemoryBudgetMb".into(),
            toml::Value::Integer(t.streaming_config.memory_budget_mb as i64),
        );
        streaming.insert(
            "MaxConcurrentLoads".into(),
            toml::Value::Integer(t.streaming_config.max_concurrent_loads as i64),
        );
        streaming.insert(
            "MipStreaming".into(),
            toml::Value::Boolean(t.streaming_config.mip_streaming),
        );
        table.insert("Streaming".into(), toml::Value::Table(streaming));

        Some(toml::Value::Table(table))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "expected TOML table".to_string(),
            })?;

        let terrain_data_id = parse_asset_id_field(table, "TerrainData", AssetId::NIL)?;
        let grid_x = int_field(table, "GridSizeX", 0, 0, u32::MAX as i64)? as u32;
        let grid_y = int_field(table, "GridSizeY", 0, 0, u32::MAX as i64)? as u32;
        let tile_world_size = float_field(table, "TileWorldSize", 0.0)?;
        let world_origin_x = float_field(table, "WorldOriginX", 0.0)?;
        let world_origin_z = float_field(table, "WorldOriginZ", 0.0)?;
        let clipmap_levels = int_field(table, "ClipmapLevels", 6, 0, u32::MAX as i64)? as u32;
        let clipmap_base_resolution =
            int_field(table, "ClipmapBaseResolution", 64, 0, u32::MAX as i64)? as u32;
        let collision_resolution =
            int_field(table, "CollisionResolution", 0, 0, u32::MAX as i64)? as u32;

        let streaming_config = parse_streaming_table(table)?;

        // Resolve the terrain-data handle through the `AssetServer` when
        // present so the asset (and its transitive deps — layer textures,
        // tile blobs streamed on demand) start loading. Falling back to
        // `Handle::new` when no server is wired preserves test fixtures
        // that hand-populate handles. Mirrors the pattern used by
        // `acacia_render2d::sprite_renderer_serde::deserialize_fn`.
        let terrain_data = if terrain_data_id != AssetId::NIL {
            if let Some(server) = world.get_resource::<acacia_loader::AssetServer>() {
                server.load::<TerrainData>(terrain_data_id)
            } else {
                Handle::<TerrainData>::new(terrain_data_id)
            }
        } else {
            Handle::<TerrainData>::new(terrain_data_id)
        };

        let terrain = Terrain {
            terrain_data,
            grid_size: UVec2::new(grid_x, grid_y),
            tile_world_size,
            world_origin_xz: Vec2::new(world_origin_x, world_origin_z),
            streaming_config,
            clipmap_levels,
            clipmap_base_resolution,
            collision_resolution,
        };
        world.add_component(entity, terrain);
        Ok(())
    });

    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut table = toml::map::Map::new();
        table.insert(
            "TerrainData".into(),
            toml::Value::String(AssetId::NIL.to_string()),
        );
        table.insert("GridSizeX".into(), toml::Value::Integer(0));
        table.insert("GridSizeY".into(), toml::Value::Integer(0));
        table.insert("TileWorldSize".into(), toml::Value::Float(0.0));
        table.insert("WorldOriginX".into(), toml::Value::Float(0.0));
        table.insert("WorldOriginZ".into(), toml::Value::Float(0.0));
        table.insert("ClipmapLevels".into(), toml::Value::Integer(6));
        table.insert("ClipmapBaseResolution".into(), toml::Value::Integer(64));
        table.insert("CollisionResolution".into(), toml::Value::Integer(0));

        let defaults = StreamingConfig::default();
        let mut streaming = toml::map::Map::new();
        streaming.insert(
            "LoadDistance".into(),
            toml::Value::Float(defaults.load_distance as f64),
        );
        streaming.insert(
            "HysteresisMargin".into(),
            toml::Value::Float(defaults.hysteresis_margin as f64),
        );
        streaming.insert(
            "MemoryBudgetMb".into(),
            toml::Value::Integer(defaults.memory_budget_mb as i64),
        );
        streaming.insert(
            "MaxConcurrentLoads".into(),
            toml::Value::Integer(defaults.max_concurrent_loads as i64),
        );
        streaming.insert(
            "MipStreaming".into(),
            toml::Value::Boolean(defaults.mip_streaming),
        );
        table.insert("Streaming".into(), toml::Value::Table(streaming));

        toml::Value::Table(table)
    }));

    let mut cd = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
        SCHEMA_NAME,
        "Terrain",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    );
    cd.fields.push(desc::FieldDescriptor::new(
        "TerrainData",
        "Terrain Data",
        desc::FieldType::AssetRef { asset_type: None },
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "GridSizeX",
        "Grid Size X",
        desc::FieldType::U32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "GridSizeY",
        "Grid Size Y",
        desc::FieldType::U32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "TileWorldSize",
        "Tile World Size",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "WorldOriginX",
        "World Origin X",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "WorldOriginZ",
        "World Origin Z",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "ClipmapLevels",
        "Clipmap Levels",
        desc::FieldType::U32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "ClipmapBaseResolution",
        "Clipmap Base Resolution",
        desc::FieldType::U32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "CollisionResolution",
        "Collision Resolution",
        desc::FieldType::U32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "Streaming",
        "Streaming",
        desc::FieldType::Table {
            fields: vec![
                desc::FieldDescriptor::new("LoadDistance", "Load Distance", desc::FieldType::F32),
                desc::FieldDescriptor::new(
                    "HysteresisMargin",
                    "Hysteresis Margin",
                    desc::FieldType::F32,
                ),
                desc::FieldDescriptor::new(
                    "MemoryBudgetMb",
                    "Memory Budget (MB)",
                    desc::FieldType::U32,
                ),
                desc::FieldDescriptor::new(
                    "MaxConcurrentLoads",
                    "Max Concurrent Loads",
                    desc::FieldType::U32,
                ),
                desc::FieldDescriptor::new("MipStreaming", "Mip Streaming", desc::FieldType::Bool),
            ],
        },
    ));

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        SCHEMA_NAME,
        cd,
        type_id,
        serialize_fn,
        deserialize_fn,
        default_fn,
        Vec::new(),
    ));
}

fn register_terrain_streaming_source_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SOURCE_SCHEMA_NAME).is_some() {
        return;
    }

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let source = world.get_component::<TerrainStreamingSource>(entity)?;
        let mut table = toml::map::Map::new();
        table.insert("Enabled".into(), toml::Value::Boolean(source.enabled));
        Some(toml::Value::Table(table))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SOURCE_SCHEMA_NAME.to_string(),
                message: "expected TOML table".to_string(),
            })?;
        let enabled = match table.get("Enabled") {
            Some(value) => value
                .as_bool()
                .ok_or_else(|| NodeError::ComponentDeserialize {
                    component: SOURCE_SCHEMA_NAME.to_string(),
                    message: "field 'Enabled' must be a boolean".to_string(),
                })?,
            None => true,
        };
        world.add_component(entity, TerrainStreamingSource { enabled });
        Ok(())
    });

    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut table = toml::map::Map::new();
        table.insert("Enabled".into(), toml::Value::Boolean(true));
        toml::Value::Table(table)
    }));

    let mut cd = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(SOURCE_DESCRIPTOR_KEY).unwrap(),
        SOURCE_SCHEMA_NAME,
        "Terrain Streaming Source",
        desc::ComponentCategory::Custom("terrain".to_string()),
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    );
    cd.fields.push(desc::FieldDescriptor::new(
        "Enabled",
        "Enabled",
        desc::FieldType::Bool,
    ));

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        SOURCE_SCHEMA_NAME,
        cd,
        ComponentTypeId::of::<TerrainStreamingSource>(),
        serialize_fn,
        deserialize_fn,
        default_fn,
        Vec::new(),
    ));
}

// ---------------------------------------------------------------------------
// Field helpers
// ---------------------------------------------------------------------------
//
// Inline copies of the same helpers used by `mesh_filter_serde.rs` — keeps
// `acacia-terrain` from taking a dependency on `acacia-render2d::serde_helpers`
// just for parsing.

fn field_error(name: &str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: SCHEMA_NAME.to_string(),
        message: format!("field '{name}' {}", message.into()),
    }
}

fn float_field(
    table: &toml::map::Map<String, toml::Value>,
    name: &str,
    default: f32,
) -> Result<f32, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_float()
        .map(|v| v as f32)
        .or_else(|| value.as_integer().map(|i| i as f32))
        .ok_or_else(|| field_error(name, "must be a float"))
}

fn int_field(
    table: &toml::map::Map<String, toml::Value>,
    name: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let value = value
        .as_integer()
        .ok_or_else(|| field_error(name, "must be an integer"))?;
    if !(min..=max).contains(&value) {
        return Err(field_error(
            name,
            format!("must be between {min} and {max}"),
        ));
    }
    Ok(value)
}

fn bool_field(
    table: &toml::map::Map<String, toml::Value>,
    name: &str,
    default: bool,
) -> Result<bool, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_bool()
        .ok_or_else(|| field_error(name, "must be a boolean"))
}

fn parse_asset_id_field(
    table: &toml::map::Map<String, toml::Value>,
    name: &str,
    default: AssetId,
) -> Result<AssetId, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let Some(text) = value.as_str() else {
        return Err(field_error(name, "must be an asset id string"));
    };
    text.parse::<AssetId>()
        .map_err(|err| field_error(name, format!("must be a valid asset id: {err}")))
}

fn parse_streaming_table(
    table: &toml::map::Map<String, toml::Value>,
) -> Result<StreamingConfig, NodeError> {
    let defaults = StreamingConfig::default();
    let Some(value) = table.get("Streaming") else {
        return Ok(defaults);
    };
    let streaming = value
        .as_table()
        .ok_or_else(|| field_error("Streaming", "must be a TOML table"))?;
    Ok(StreamingConfig {
        load_distance: float_field(streaming, "LoadDistance", defaults.load_distance)?,
        hysteresis_margin: float_field(streaming, "HysteresisMargin", defaults.hysteresis_margin)?,
        memory_budget_mb: int_field(
            streaming,
            "MemoryBudgetMb",
            defaults.memory_budget_mb as i64,
            0,
            u32::MAX as i64,
        )? as u32,
        max_concurrent_loads: int_field(
            streaming,
            "MaxConcurrentLoads",
            defaults.max_concurrent_loads as i64,
            0,
            u32::MAX as i64,
        )? as u32,
        mip_streaming: bool_field(streaming, "MipStreaming", defaults.mip_streaming)?,
        auto_save: bool_field(streaming, "AutoSave", defaults.auto_save)?,
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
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
        let value = (descriptor.serialize_fn)(&world, entity).unwrap();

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
        let value: toml::Value = toml::from_str(&toml_text).expect("parse minimal TOML");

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
        let err =
            (descriptor.deserialize_fn)(&mut world, entity, &toml::Value::Integer(42)).unwrap_err();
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
        let value = (descriptor.serialize_fn)(&world, entity).unwrap();
        let loaded = world.spawn();
        (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();

        assert_eq!(
            world
                .get_component::<TerrainStreamingSource>(loaded)
                .copied(),
            Some(TerrainStreamingSource { enabled: false })
        );
    }
}

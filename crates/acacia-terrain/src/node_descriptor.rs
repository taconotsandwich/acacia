//! Derived `NodeComponentDescriptor` registration for [`Terrain3D`] and
//! [`TerrainStreamingSource`].
//!
//! Value representation (mirrors the spec's the design notes §10 node-file
//! example):
//!
//! ```toml
//! [node.components.Terrain3D]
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
//! [node.components.Terrain3D.Streaming]
//! LoadDistance = 1000.0
//! HysteresisMargin = 128.0
//! MemoryBudgetMb = 512
//! MaxConcurrentLoads = 4
//! ```
//!
//! `TerrainData` is an asset reference serialised as a UUID string. All
//! other fields mirror the corresponding `Terrain3D` ECS component field,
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
//! the [`Terrain3D`] component the same way [`crate::plugin::TerrainPlugin3D`]
//! tests do when spawning by hand.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::{AssetId, ComponentTypeId};
use acacia_node::node_component::group_key;
use acacia_node::{
    DescriptorField, DescriptorFieldGroup, DeserializeFn, NodeComponent, NodeComponentDescriptor,
    NodeComponentRegistry, NodeError,
};
use glam::{UVec2, Vec2};

use crate::components::{StreamingConfig, Terrain3D, TerrainStreamingSource};
use crate::data::TerrainData;

/// The two authored scalar keys that cache a terrain's tile-grid dimensions.
pub(crate) struct GridSizeKeys;

impl DescriptorFieldGroup for GridSizeKeys {
    type Value = UVec2;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["X", "Y"]
            .into_iter()
            .map(|axis| {
                desc::field_descriptor!(
                    format!("{field}{axis}"),
                    format!("{_display} {axis}"),
                    desc::FieldType::U32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(format!("{field}X"), value.x.encode_field());
        table.insert(format!("{field}Y"), value.y.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(UVec2::new(
            group_key(component, &format!("{field}X"), table, 0)?,
            group_key(component, &format!("{field}Y"), table, 0)?,
        ))
    }
}

/// The X/Z node-file scalars stored in the component's X/Y `Vec2`.
pub(crate) struct WorldOriginKeys;

impl DescriptorFieldGroup for WorldOriginKeys {
    type Value = Vec2;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["X", "Z"]
            .into_iter()
            .map(|axis| {
                desc::field_descriptor!(
                    format!("{field}{axis}"),
                    format!("{_display} {axis}"),
                    desc::FieldType::F32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(format!("{field}X"), value.x.encode_field());
        table.insert(format!("{field}Z"), value.y.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(Vec2::new(
            group_key(component, &format!("{field}X"), table, 0.0)?,
            group_key(component, &format!("{field}Z"), table, 0.0)?,
        ))
    }
}

/// The nested `[Streaming]` table and its per-key defaults.
pub(crate) struct StreamingConfigTable;

impl DescriptorFieldGroup for StreamingConfigTable {
    type Value = StreamingConfig;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::Table {
                fields: vec![
                    desc::field_descriptor!("LoadDistance", "Load Distance", desc::FieldType::F32),
                    desc::field_descriptor!(
                        "HysteresisMargin",
                        "Hysteresis Margin",
                        desc::FieldType::F32,
                    ),
                    desc::field_descriptor!(
                        "MemoryBudgetMb",
                        "Memory Budget (MB)",
                        desc::FieldType::U32,
                    ),
                    desc::field_descriptor!(
                        "MaxConcurrentLoads",
                        "Max Concurrent Loads",
                        desc::FieldType::U32,
                    ),
                    desc::field_descriptor!("MipStreaming", "Mip Streaming", desc::FieldType::Bool),
                ],
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let mut streaming = Table::new();
        streaming.insert(
            "LoadDistance".to_string(),
            value.load_distance.encode_field(),
        );
        streaming.insert(
            "HysteresisMargin".to_string(),
            value.hysteresis_margin.encode_field(),
        );
        streaming.insert(
            "MemoryBudgetMb".to_string(),
            value.memory_budget_mb.encode_field(),
        );
        streaming.insert(
            "MaxConcurrentLoads".to_string(),
            value.max_concurrent_loads.encode_field(),
        );
        streaming.insert(
            "MipStreaming".to_string(),
            value.mip_streaming.encode_field(),
        );
        table.insert(field.to_string(), Value::Table(streaming));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let defaults = StreamingConfig::default();
        let Some(value) = table.get(field) else {
            return Ok(defaults);
        };
        let streaming = value.as_table().ok_or_else(|| {
            acacia_node::node_component::field_error(component, field, "must be a value table")
        })?;
        let max_concurrent_loads = group_key(
            component,
            "MaxConcurrentLoads",
            streaming,
            defaults.max_concurrent_loads,
        )?;
        if max_concurrent_loads == 0 {
            return Err(acacia_node::node_component::field_error(
                component,
                "MaxConcurrentLoads",
                "must be at least 1",
            ));
        }

        Ok(StreamingConfig {
            load_distance: group_key(component, "LoadDistance", streaming, defaults.load_distance)?,
            hysteresis_margin: group_key(
                component,
                "HysteresisMargin",
                streaming,
                defaults.hysteresis_margin,
            )?,
            memory_budget_mb: group_key(
                component,
                "MemoryBudgetMb",
                streaming,
                defaults.memory_budget_mb,
            )?,
            max_concurrent_loads,
            mip_streaming: group_key(component, "MipStreaming", streaming, defaults.mip_streaming)?,
            auto_save: group_key(component, "AutoSave", streaming, defaults.auto_save)?,
        })
    }
}

/// Register the [`Terrain3D`] and [`TerrainStreamingSource`] components with the
/// given [`NodeComponentRegistry`].
///
/// Both registrations are generated from their component field lists. Calling
/// this function again replaces each entry with an equivalent registration,
/// so the public entry point remains idempotent.
pub fn register_terrain_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(TerrainStreamingSource::node_component_registration());

    let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
        let mut terrain = Terrain3D::decode_component(value)?;

        // Server resolution starts the asset and its transitive dependencies at node
        // activation; the decoded handle remains the fallback for serverless test fixtures.
        if terrain.terrain_data.id() != AssetId::NIL
            && let Some(server) = world.get_resource::<acacia_loader::AssetServer>()
        {
            terrain.terrain_data = server.load::<TerrainData>(terrain.terrain_data.id());
        }

        world.add_component(entity, terrain);
        Ok(())
    });
    let registration = NodeComponentDescriptor::with_component_descriptor(
        Terrain3D::COMPONENT_NAME,
        Terrain3D::component_descriptor(),
        ComponentTypeId::of::<Terrain3D>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let registration =
        acacia_node::node_component::with_authoring_codecs::<Terrain3D>(registration);
    registry.register_custom(registration);
}

#[cfg(test)]
#[path = "tests/node_descriptor/mod.rs"]
mod tests;

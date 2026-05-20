//! `NodeComponentDescriptor` registration for [`Tilemap`].
//!
//! TOML representation (mirrors the spec's node-file example):
//!
//! ```toml
//! [node.components.Tilemap]
//! Tileset = "00000000-0000-0000-0000-000000000000"
//! SizeX = 64
//! SizeY = 32
//! TileData = "00000000-0000-0000-0000-000000000000"
//! SortLayer = 0
//! SortOrder = 0
//! ```
//!
//! `Tileset` and `TileData` are asset references serialised as UUID strings.
//! `SizeX`/`SizeY` are split into scalars per the project convention used by
//! `sprite_renderer_serde.rs`.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use acacia_sprite::serde_helpers::{int_field, parse_asset_id_field};
use glam::UVec2;

use crate::tile_data::TileData;
use crate::tilemap::Tilemap;
use crate::tileset::Tileset;

const SCHEMA_NAME: &str = "Tilemap";
const DESCRIPTOR_KEY: &str = "acacia.tilemap.Tilemap";

pub fn register_tilemap_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<Tilemap>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let m = world.get_component::<Tilemap>(entity)?;
        let mut t = toml::map::Map::new();
        t.insert(
            "Tileset".into(),
            toml::Value::String(m.tileset.id().to_string()),
        );
        t.insert(
            "TileData".into(),
            toml::Value::String(m.tile_data.id().to_string()),
        );
        t.insert("SizeX".into(), toml::Value::Integer(m.size.x as i64));
        t.insert("SizeY".into(), toml::Value::Integer(m.size.y as i64));
        t.insert(
            "SortLayer".into(),
            toml::Value::Integer(m.sort_layer as i64),
        );
        t.insert(
            "SortOrder".into(),
            toml::Value::Integer(m.sort_order as i64),
        );
        Some(toml::Value::Table(t))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "expected TOML table".to_string(),
            })?;

        let tileset_id = parse_asset_id_field(SCHEMA_NAME, t, "Tileset", AssetId::NIL)?;
        let tile_data_id = parse_asset_id_field(SCHEMA_NAME, t, "TileData", AssetId::NIL)?;
        let size_x = int_field(SCHEMA_NAME, t, "SizeX", 0, 0, u32::MAX as i64)? as u32;
        let size_y = int_field(SCHEMA_NAME, t, "SizeY", 0, 0, u32::MAX as i64)? as u32;
        let sort_layer = int_field(SCHEMA_NAME, t, "SortLayer", 0, 0, u8::MAX as i64)? as u8;
        let sort_order = int_field(
            SCHEMA_NAME,
            t,
            "SortOrder",
            0,
            i16::MIN as i64,
            i16::MAX as i64,
        )? as i16;

        let tilemap = Tilemap::empty(
            Handle::<Tileset>::new(tileset_id),
            Handle::<TileData>::new(tile_data_id),
            UVec2::new(size_x, size_y),
            sort_layer,
            sort_order,
        );
        world.add_component(entity, tilemap);
        Ok(())
    });

    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = toml::map::Map::new();
        t.insert(
            "Tileset".into(),
            toml::Value::String(AssetId::NIL.to_string()),
        );
        t.insert(
            "TileData".into(),
            toml::Value::String(AssetId::NIL.to_string()),
        );
        t.insert("SizeX".into(), toml::Value::Integer(0));
        t.insert("SizeY".into(), toml::Value::Integer(0));
        t.insert("SortLayer".into(), toml::Value::Integer(0));
        t.insert("SortOrder".into(), toml::Value::Integer(0));
        toml::Value::Table(t)
    }));

    let mut cd = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
        SCHEMA_NAME,
        "Tilemap",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
    );
    cd.fields.push(desc::FieldDescriptor::new(
        "Tileset",
        "Tileset",
        desc::FieldType::AssetRef { asset_type: None },
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "TileData",
        "Tile Data",
        desc::FieldType::AssetRef { asset_type: None },
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "SizeX",
        "Width",
        desc::FieldType::U32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "SizeY",
        "Height",
        desc::FieldType::U32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "SortLayer",
        "Sort Layer",
        desc::FieldType::U32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "SortOrder",
        "Sort Order",
        desc::FieldType::I32,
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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn descriptor_round_trips() {
        let mut world = World::new();
        world.register_component::<Tilemap>("Tilemap");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        let tileset_id = AssetId::new();
        let tile_data_id = AssetId::new();
        let e = world.spawn();
        let m = Tilemap::empty(
            Handle::<Tileset>::new(tileset_id),
            Handle::<TileData>::new(tile_data_id),
            UVec2::new(64, 32),
            2,
            -3,
        );
        world.add_component(e, m);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn)(&world, e).unwrap();

        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let m2 = world.get_component::<Tilemap>(loaded).unwrap();
        assert_eq!(m2.tileset.id(), tileset_id);
        assert_eq!(m2.tile_data.id(), tile_data_id);
        assert_eq!(m2.size, UVec2::new(64, 32));
        assert_eq!(m2.sort_layer, 2);
        assert_eq!(m2.sort_order, -3);
        // Tile array is allocated empty pending hydration.
        assert_eq!(m2.tiles.len(), 64 * 32);
        assert!(m2.tiles.iter().all(|t| t.is_none()));
    }

    #[test]
    fn deserialize_with_missing_optional_fields_defaults_to_zero() {
        let mut world = World::new();
        world.register_component::<Tilemap>("Tilemap");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        let mut t = toml::map::Map::new();
        t.insert(
            "Tileset".into(),
            toml::Value::String(AssetId::new().to_string()),
        );
        t.insert(
            "TileData".into(),
            toml::Value::String(AssetId::new().to_string()),
        );
        // SizeX/SizeY/SortLayer/SortOrder omitted — should default to 0.
        let v = toml::Value::Table(t);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let e = world.spawn();
        (d.deserialize_fn)(&mut world, e, &v).unwrap();

        let m = world.get_component::<Tilemap>(e).unwrap();
        assert_eq!(m.size, UVec2::ZERO);
        assert_eq!(m.sort_layer, 0);
        assert_eq!(m.sort_order, 0);
        assert!(m.tiles.is_empty());
    }

    #[test]
    fn deserialize_rejects_non_table_value() {
        let mut world = World::new();
        world.register_component::<Tilemap>("Tilemap");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let e = world.spawn();
        let err = (d.deserialize_fn)(&mut world, e, &toml::Value::Integer(7)).unwrap_err();
        assert!(matches!(err, NodeError::ComponentDeserialize { .. }));
    }

    #[test]
    fn deserialize_from_canonical_toml_text() {
        // Parses the exact TOML schema documented in this module's header
        // comment from a literal string, then runs the descriptor's
        // `deserialize_fn` against the resulting `toml::Value`. Catches
        // regressions where the documented on-disk format and the
        // descriptor's field names drift apart.
        let mut world = World::new();
        world.register_component::<Tilemap>("Tilemap");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        let tileset_id = AssetId::new();
        let tile_data_id = AssetId::new();
        let toml_text = format!(
            r#"
Tileset = "{tileset_id}"
SizeX = 8
SizeY = 4
TileData = "{tile_data_id}"
SortLayer = 1
SortOrder = -2
"#
        );
        let value: toml::Value = toml::from_str(&toml_text).expect("parse canonical TOML");

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let entity = world.spawn();
        (d.deserialize_fn)(&mut world, entity, &value).expect("deserialize");

        let m = world.get_component::<Tilemap>(entity).unwrap();
        assert_eq!(m.tileset.id(), tileset_id);
        assert_eq!(m.tile_data.id(), tile_data_id);
        assert_eq!(m.size, UVec2::new(8, 4));
        assert_eq!(m.sort_layer, 1);
        assert_eq!(m.sort_order, -2);
    }
}

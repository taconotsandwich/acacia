//! `NodeComponentDescriptor` registration for [`Tilemap2D`].
//!
//! value representation (mirrors the spec's node-file example):
//!
//! ```toml
//! [node.components.Tilemap2D]
//! Tileset = "00000000-0000-0000-0000-000000000000"
//! SizeX = 64
//! SizeY = 32
//! TileData = "00000000-0000-0000-0000-000000000000"
//! SortLayer = 0
//! SortOrder = 0
//! Projection = "Orthogonal"  # or "Isometric"; required
//! ```
//!
//! `Tileset` and `TileData` are asset references serialised as UUID strings.
//! `SizeX`/`SizeY` are split into scalars per the project convention used by
//! `sprite_renderer_serde.rs`. `Projection` is an optional string enum.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use acacia_render2d::serde_helpers::{int_field, parse_asset_id_field};
use glam::UVec2;

use crate::tile_data::TileData;
use crate::tilemap::{Projection, Tilemap2D};
use crate::tileset::Tileset;

const SCHEMA_NAME: &str = "Tilemap2D";
const DESCRIPTOR_KEY: &str = "acacia.render2d.Tilemap2D";

pub fn register_tilemap_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<Tilemap2D>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(m) = world.get_component::<Tilemap2D>(entity) else {
            return Ok(None);
        };
        let mut t = acacia_binary::Table::new();
        t.insert(
            "Tileset".into(),
            acacia_binary::Value::String(m.tileset().id().to_string()),
        );
        t.insert(
            "TileData".into(),
            acacia_binary::Value::String(m.tile_data().id().to_string()),
        );
        t.insert(
            "SizeX".into(),
            acacia_binary::Value::Integer(m.size().x as i64),
        );
        t.insert(
            "SizeY".into(),
            acacia_binary::Value::Integer(m.size().y as i64),
        );
        t.insert(
            "SortLayer".into(),
            acacia_binary::Value::Integer(m.sort_layer as i64),
        );
        t.insert(
            "SortOrder".into(),
            acacia_binary::Value::Integer(m.sort_order as i64),
        );
        t.insert(
            "Projection".into(),
            acacia_binary::Value::String(projection_to_str(m.projection()).into()),
        );
        Ok(Some(acacia_binary::Value::Table(t)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "expected value table".to_string(),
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
        let projection = parse_projection_field(t)?;

        // Resolve handles through the `AssetServer` when present so the
        // referenced Tileset + TileData (and their transitive deps such as
        // the TextureAtlas) start loading. Falling back to bare `Handle::new`
        // when no server is wired preserves test fixtures that hand-populate
        // handles via `set_loaded`. Mirrors the pattern in
        // `acacia_render2d::sprite_renderer_serde::deserialize_fn`.
        let (tileset_handle, tile_data_handle) = {
            let server_opt = world.get_resource::<acacia_loader::AssetServer>();
            let ts = if tileset_id != AssetId::NIL {
                match server_opt.as_deref() {
                    Some(server) => server.load::<Tileset>(tileset_id),
                    None => Handle::<Tileset>::new(tileset_id),
                }
            } else {
                Handle::<Tileset>::new(tileset_id)
            };
            let td = if tile_data_id != AssetId::NIL {
                match server_opt.as_deref() {
                    Some(server) => server.load::<TileData>(tile_data_id),
                    None => Handle::<TileData>::new(tile_data_id),
                }
            } else {
                Handle::<TileData>::new(tile_data_id)
            };
            (ts, td)
        };

        let tilemap = Tilemap2D::empty(
            tileset_handle,
            tile_data_handle,
            UVec2::new(size_x, size_y),
            sort_layer,
            sort_order,
        )
        .with_projection(projection);
        world.add_component(entity, tilemap);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert(
            "Tileset".into(),
            acacia_binary::Value::String(AssetId::NIL.to_string()),
        );
        t.insert(
            "TileData".into(),
            acacia_binary::Value::String(AssetId::NIL.to_string()),
        );
        t.insert("SizeX".into(), acacia_binary::Value::Integer(0));
        t.insert("SizeY".into(), acacia_binary::Value::Integer(0));
        t.insert("SortLayer".into(), acacia_binary::Value::Integer(0));
        t.insert("SortOrder".into(), acacia_binary::Value::Integer(0));
        t.insert(
            "Projection".into(),
            acacia_binary::Value::String(projection_to_str(Projection::Orthogonal).into()),
        );
        Ok(acacia_binary::Value::Table(t))
    }));

    let cd = {
        let mut cd = desc::component_descriptor!(
            desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
            SCHEMA_NAME,
            "Tilemap2D",
            desc::ComponentCategory::Rendering,
            desc::ComponentClassification::authoring(),
            desc::ComponentDimension::Requires2D,
        );
        cd.fields.push(desc::field_descriptor!(
            "Tileset",
            "Tileset",
            desc::FieldType::AssetRef { asset_type: None },
        ));
        cd.fields.push(desc::field_descriptor!(
            "TileData",
            "Tile Data",
            desc::FieldType::AssetRef { asset_type: None },
        ));
        cd.fields.push(desc::field_descriptor!(
            "SizeX",
            "Width",
            desc::FieldType::U32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "SizeY",
            "Height",
            desc::FieldType::U32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "SortLayer",
            "Sort Layer",
            desc::FieldType::U32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "SortOrder",
            "Sort Order",
            desc::FieldType::I32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "Projection",
            "Projection",
            desc::enum_field_type!(vec!["Orthogonal".into(), "Isometric".into()]),
        ));
        cd
    };

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        SCHEMA_NAME,
        cd,
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

/// Canonical TOML string name for each [`Projection`] variant.
#[cfg(any(feature = "authoring", test))]
fn projection_to_str(p: Projection) -> &'static str {
    match p {
        Projection::Orthogonal => "Orthogonal",
        Projection::Isometric => "Isometric",
    }
}

/// Read the required v1 `Projection` field.
fn parse_projection_field(t: &acacia_binary::Table) -> Result<Projection, NodeError> {
    let v = t
        .get("Projection")
        .ok_or_else(|| NodeError::ComponentDeserialize {
            component: SCHEMA_NAME.to_string(),
            message: "missing required Projection field".to_string(),
        })?;
    let name = v.as_str().ok_or_else(|| NodeError::ComponentDeserialize {
        component: SCHEMA_NAME.to_string(),
        message: "Projection must be a string".to_string(),
    })?;
    match name {
        "Orthogonal" => Ok(Projection::Orthogonal),
        "Isometric" => Ok(Projection::Isometric),
        other => Err(NodeError::ComponentDeserialize {
            component: SCHEMA_NAME.to_string(),
            message: format!(
                "unknown Projection variant '{other}'; expected 'Orthogonal' or 'Isometric'"
            ),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn descriptor_round_trips() {
        let mut world = World::new();
        world.register_component::<Tilemap2D>("Tilemap2D");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        let tileset_id = AssetId::new();
        let tile_data_id = AssetId::new();
        let e = world.spawn();
        let m = Tilemap2D::empty(
            Handle::<Tileset>::new(tileset_id),
            Handle::<TileData>::new(tile_data_id),
            UVec2::new(64, 32),
            2,
            -3,
        );
        world.add_component(e, m);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();

        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let m2 = world.get_component::<Tilemap2D>(loaded).unwrap();
        assert_eq!(m2.tileset().id(), tileset_id);
        assert_eq!(m2.tile_data().id(), tile_data_id);
        assert_eq!(m2.size(), UVec2::new(64, 32));
        assert_eq!(m2.sort_layer, 2);
        assert_eq!(m2.sort_order, -3);
        // Tile array is allocated empty pending hydration.
        assert_eq!(m2.tiles().len(), 64 * 32);
        assert!(m2.tiles().iter().all(|t| t.is_empty()));
        // Default projection survives a round-trip.
        assert_eq!(m2.projection(), Projection::Orthogonal);
    }

    #[test]
    fn projection_round_trips_orthogonal_and_isometric() {
        // Round-trip both Projection variants through serialize → deserialize.
        // The exercise also covers the canonical TOML string names so a
        // converter writing `Projection = "Isometric"` lands a working iso
        // tilemap.
        for variant in [Projection::Orthogonal, Projection::Isometric] {
            let mut world = World::new();
            world.register_component::<Tilemap2D>("Tilemap2D");
            let mut registry = NodeComponentRegistry::new();
            register_tilemap_descriptor(&mut registry);

            let e = world.spawn();
            let m = Tilemap2D::empty(
                Handle::<Tileset>::new(AssetId::new()),
                Handle::<TileData>::new(AssetId::new()),
                UVec2::new(8, 8),
                0,
                0,
            )
            .with_projection(variant);
            world.add_component(e, m);

            let d = registry.get_by_name(SCHEMA_NAME).unwrap();
            let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
                .unwrap()
                .unwrap();

            // Confirm the TOML string carries the canonical variant name.
            let projection_str = v
                .as_table()
                .and_then(|t| t.get("Projection"))
                .and_then(|v| v.as_str())
                .expect("Projection field present as string");
            let expected_str = match variant {
                Projection::Orthogonal => "Orthogonal",
                Projection::Isometric => "Isometric",
            };
            assert_eq!(projection_str, expected_str);

            let loaded = world.spawn();
            (d.deserialize_fn)(&mut world, loaded, &v).unwrap();
            let m2 = world.get_component::<Tilemap2D>(loaded).unwrap();
            assert_eq!(m2.projection(), variant);
        }
    }

    #[test]
    fn projection_is_required() {
        let mut world = World::new();
        world.register_component::<Tilemap2D>("Tilemap2D");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        // The sole schema requires an explicit projection.
        let mut t = acacia_binary::Table::new();
        t.insert(
            "Tileset".into(),
            acacia_binary::Value::String(AssetId::new().to_string()),
        );
        t.insert(
            "TileData".into(),
            acacia_binary::Value::String(AssetId::new().to_string()),
        );
        t.insert("SizeX".into(), acacia_binary::Value::Integer(2));
        t.insert("SizeY".into(), acacia_binary::Value::Integer(2));
        let v = acacia_binary::Value::Table(t);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let e = world.spawn();
        let err = (d.deserialize_fn)(&mut world, e, &v).unwrap_err();
        assert!(matches!(err, NodeError::ComponentDeserialize { .. }));
    }

    #[test]
    fn projection_rejects_unknown_variant() {
        let mut world = World::new();
        world.register_component::<Tilemap2D>("Tilemap2D");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        let mut t = acacia_binary::Table::new();
        t.insert(
            "Tileset".into(),
            acacia_binary::Value::String(AssetId::new().to_string()),
        );
        t.insert(
            "TileData".into(),
            acacia_binary::Value::String(AssetId::new().to_string()),
        );
        t.insert("SizeX".into(), acacia_binary::Value::Integer(2));
        t.insert("SizeY".into(), acacia_binary::Value::Integer(2));
        t.insert(
            "Projection".into(),
            acacia_binary::Value::String("Hexagonal".into()),
        );
        let v = acacia_binary::Value::Table(t);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let e = world.spawn();
        let err = (d.deserialize_fn)(&mut world, e, &v).unwrap_err();
        assert!(matches!(err, NodeError::ComponentDeserialize { .. }));
    }

    #[test]
    fn deserialize_with_missing_optional_fields_defaults_to_zero() {
        let mut world = World::new();
        world.register_component::<Tilemap2D>("Tilemap2D");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        let mut t = acacia_binary::Table::new();
        t.insert(
            "Tileset".into(),
            acacia_binary::Value::String(AssetId::new().to_string()),
        );
        t.insert(
            "TileData".into(),
            acacia_binary::Value::String(AssetId::new().to_string()),
        );
        t.insert(
            "Projection".into(),
            acacia_binary::Value::String("Orthogonal".into()),
        );
        // SizeX/SizeY/SortLayer/SortOrder omitted — should default to 0.
        let v = acacia_binary::Value::Table(t);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let e = world.spawn();
        (d.deserialize_fn)(&mut world, e, &v).unwrap();

        let m = world.get_component::<Tilemap2D>(e).unwrap();
        assert_eq!(m.size(), UVec2::ZERO);
        assert_eq!(m.sort_layer, 0);
        assert_eq!(m.sort_order, 0);
        assert!(m.tiles().is_empty());
    }

    #[test]
    fn deserialize_rejects_non_table_value() {
        let mut world = World::new();
        world.register_component::<Tilemap2D>("Tilemap2D");
        let mut registry = NodeComponentRegistry::new();
        register_tilemap_descriptor(&mut registry);

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let e = world.spawn();
        let err = (d.deserialize_fn)(&mut world, e, &acacia_binary::Value::Integer(7)).unwrap_err();
        assert!(matches!(err, NodeError::ComponentDeserialize { .. }));
    }

    #[test]
    fn deserialize_from_canonical_toml_text() {
        // Parses the exact TOML schema documented in this module's header
        // comment from a literal string, then runs the descriptor's
        // `deserialize_fn` against the resulting `acacia_binary::Value`. Catches
        // regressions where the documented on-disk format and the
        // descriptor's field names drift apart.
        let mut world = World::new();
        world.register_component::<Tilemap2D>("Tilemap2D");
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
Projection = "Isometric"
"#
        );
        let value: acacia_binary::Value = toml::from_str(&toml_text).expect("parse canonical TOML");

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let entity = world.spawn();
        (d.deserialize_fn)(&mut world, entity, &value).expect("deserialize");

        let m = world.get_component::<Tilemap2D>(entity).unwrap();
        assert_eq!(m.tileset().id(), tileset_id);
        assert_eq!(m.tile_data().id(), tile_data_id);
        assert_eq!(m.size(), UVec2::new(8, 4));
        assert_eq!(m.sort_layer, 1);
        assert_eq!(m.sort_order, -2);
        assert_eq!(m.projection(), Projection::Isometric);
    }
}

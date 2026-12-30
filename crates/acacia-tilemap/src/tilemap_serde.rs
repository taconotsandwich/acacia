//! `NodeComponentDescriptor` registration for [`Tilemap2D`].
//!
//! value representation:
//!
//! ```toml
//! [node.components.Tilemap2D]
//! Tileset = "00000000-0000-0000-0000-000000000000"
//! TileData = "00000000-0000-0000-0000-000000000000"
//! SortLayer = 0
//! SortOrder = 0
//! Projection = "Orthogonal"  # "Isometric", "Staggered" or "Hexagonal"; orthogonal when absent
//! StaggerAxis = "Y"          # or "X"
//! StaggerIndex = "Odd"       # or "Even"
//! HexSideLength = 0
//! Color = [1.0, 1.0, 1.0, 1.0]  # sRGBA layer color; white when absent
//! TintPalette = [[1.0, 1.0, 1.0, 1.0], [1.0, 0.5, 0.5, 1.0]]  # empty when absent
//! ```
//!
//! `Tileset` and `TileData` are asset references serialised as UUID strings.
//! The cell bounds and cells live in the `TileData` asset, so the node holds
//! no size; a field outside this set, such as the old `SizeX`/`SizeY`, is
//! refused. An absent field takes its default; the stagger fields take
//! Tiled's (`Y`, `Odd`, `0`). `Projection` is a string enum; `Color` and
//! every `TintPalette` entry are sRGBA arrays the tilemap's tint rules
//! accept.

use acacia_core::RectInt;
use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_app::{SortLayer, SortOrder};
use acacia_binary::Value;
use acacia_core::{AssetId, Color, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{DescriptorField, NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use acacia_render2d::serde_helpers::{field_error, int_field, parse_asset_id_field};

use crate::tile_data::TileData2D;
use crate::tilemap::{Tilemap2D, TilemapProjection};
use crate::tileset::Tileset2D;
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

const SCHEMA_NAME: &str = "Tilemap2D";
const DESCRIPTOR_KEY: &str = "acacia.render2d.Tilemap2D";
const FIELDS: [&str; 11] = [
    "Tileset",
    "TileData",
    "SortLayer",
    "SortOrder",
    "Projection",
    "StaggerAxis",
    "StaggerIndex",
    "HexSideLength",
    "Color",
    "TintPalette",
    "AutoTileSeed",
];

pub fn register_tilemap_2d_descriptor(registry: &mut NodeComponentRegistry) {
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
            "SortLayer".into(),
            acacia_binary::Value::Integer(m.sort_layer().index() as i64),
        );
        t.insert(
            "SortOrder".into(),
            acacia_binary::Value::Integer(m.sort_order().value() as i64),
        );
        insert_layout(
            &mut t,
            m.projection(),
            m.stagger_axis(),
            m.stagger_index(),
            m.hex_side_length(),
        );
        t.insert("Color".into(), m.color().encode_field());
        t.insert("TintPalette".into(), palette_value(m.tint_palette()));
        t.insert("AutoTileSeed".into(), m.auto_tile_seed().encode_field());
        Ok(Some(acacia_binary::Value::Table(t)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value.as_table().ok_or_else(|| NodeError::ComponentDeserialize {
            component: SCHEMA_NAME.to_string(),
            message: "expected value table".to_string(),
        })?;
        if let Some(unknown) = t.keys().find(|key| !FIELDS.contains(&key.as_str())) {
            return Err(NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: format!("unknown field '{unknown}'"),
            });
        }

        let tileset_id = parse_asset_id_field(SCHEMA_NAME, t, "Tileset", AssetId::NIL)?;
        let tile_data_id = parse_asset_id_field(SCHEMA_NAME, t, "TileData", AssetId::NIL)?;
        let sort_layer = SortLayer::new(int_field(SCHEMA_NAME, t, "SortLayer", 0, 0, u8::MAX as i64)? as u8);
        let sort_order =
            SortOrder::new(int_field(SCHEMA_NAME, t, "SortOrder", 0, i16::MIN as i64, i16::MAX as i64)? as i16);
        let projection = field(t, "Projection", TilemapProjection::default())?;
        let stagger_axis = field(t, "StaggerAxis", TilemapStaggerAxis::default())?;
        let stagger_index = field(t, "StaggerIndex", TilemapStaggerIndex::default())?;
        let hex_side_length = field(t, "HexSideLength", 0_u32)?;
        let color = t.get("Color").map_or(Ok(Color::WHITE), |value| {
            Color::decode_field(SCHEMA_NAME, "Color", value)
        })?;
        let tint_palette = parse_tint_palette_field(t)?;
        let auto_tile_seed = field(t, "AutoTileSeed", 0_u64)?;

        // Resolve handles through the `AssetServer` when present so the
        // referenced Tileset2D + TileData2D (and their transitive deps such as
        // the TextureAtlas) start loading. Falling back to bare `Handle::new`
        // when no server is wired preserves test fixtures that hand-populate
        // handles via `set_loaded`. Mirrors the pattern in
        // `acacia_render2d::sprite_renderer_serde::deserialize_fn`.
        let (tileset_handle, tile_data_handle) = {
            let server_opt = world.get_resource::<acacia_loader::AssetServer>();
            let ts = if tileset_id != AssetId::NIL {
                match server_opt.as_deref() {
                    Some(server) => server.load::<Tileset2D>(tileset_id),
                    None => Handle::<Tileset2D>::new(tileset_id),
                }
            } else {
                Handle::<Tileset2D>::new(tileset_id)
            };
            let td = if tile_data_id != AssetId::NIL {
                match server_opt.as_deref() {
                    Some(server) => server.load::<TileData2D>(tile_data_id),
                    None => Handle::<TileData2D>::new(tile_data_id),
                }
            } else {
                Handle::<TileData2D>::new(tile_data_id)
            };
            (ts, td)
        };

        let mut tilemap = Tilemap2D::empty(
            tileset_handle,
            tile_data_handle,
            RectInt::default(),
            sort_layer,
            sort_order,
        )
        .with_projection(projection)
        .with_stagger_axis(stagger_axis)
        .with_stagger_index(stagger_index)
        .with_hex_side_length(hex_side_length)
        .with_auto_tile_seed(auto_tile_seed);
        tilemap
            .set_color(color)
            .map_err(|error| field_error(SCHEMA_NAME, "Color", format!("is refused: {error}")))?;
        tilemap
            .set_tint_palette(&tint_palette)
            .map_err(|error| field_error(SCHEMA_NAME, "TintPalette", format!("is refused: {error}")))?;
        world.add_component(entity, tilemap);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert("Tileset".into(), acacia_binary::Value::String(AssetId::NIL.to_string()));
        t.insert(
            "TileData".into(),
            acacia_binary::Value::String(AssetId::NIL.to_string()),
        );
        t.insert("SortLayer".into(), acacia_binary::Value::Integer(0));
        t.insert("SortOrder".into(), acacia_binary::Value::Integer(0));
        insert_layout(
            &mut t,
            TilemapProjection::Orthogonal,
            TilemapStaggerAxis::default(),
            TilemapStaggerIndex::default(),
            0,
        );
        t.insert("Color".into(), Color::WHITE.encode_field());
        t.insert("TintPalette".into(), palette_value(&[]));
        t.insert("AutoTileSeed".into(), 0_u64.encode_field());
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
        )
        .with_icon(desc::EditorIcons::SQUARES_2X2);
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
        cd.fields
            .push(desc::field_descriptor!("SortLayer", "Sort Layer", desc::FieldType::U8,));
        cd.fields
            .push(desc::field_descriptor!("SortOrder", "Sort Order", desc::FieldType::I16,));
        cd.fields.push(desc::field_descriptor!(
            "Projection",
            "Projection",
            TilemapProjection::descriptor_field_type(),
        ));
        cd.fields.push(desc::field_descriptor!(
            "StaggerAxis",
            "Stagger Axis",
            TilemapStaggerAxis::descriptor_field_type(),
        ));
        cd.fields.push(desc::field_descriptor!(
            "StaggerIndex",
            "Stagger Index",
            TilemapStaggerIndex::descriptor_field_type(),
        ));
        cd.fields.push(desc::field_descriptor!(
            "HexSideLength",
            "Hex Side Length",
            u32::descriptor_field_type(),
        ));
        cd.fields.push(desc::field_descriptor!(
            "Color",
            "Color",
            Color::descriptor_field_type(),
        ));
        cd.fields.push(desc::field_descriptor!(
            "TintPalette",
            "Tint Palette",
            desc::FieldType::Array {
                element: Box::new(Color::descriptor_field_type()),
            },
        ));
        cd.fields.push(desc::field_descriptor!(
            "AutoTileSeed",
            "Auto Tile Seed",
            u64::descriptor_field_type(),
        ));
        cd
    };

    let descriptor =
        NodeComponentDescriptor::with_component_descriptor(SCHEMA_NAME, cd, type_id, deserialize_fn, Vec::new());
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

/// Write the projection and stagger fields.
#[cfg(any(feature = "authoring", test))]
fn insert_layout(
    t: &mut acacia_binary::Table,
    projection: TilemapProjection,
    stagger_axis: TilemapStaggerAxis,
    stagger_index: TilemapStaggerIndex,
    hex_side_length: u32,
) {
    t.insert("Projection".into(), projection.encode_field());
    t.insert("StaggerAxis".into(), stagger_axis.encode_field());
    t.insert("StaggerIndex".into(), stagger_index.encode_field());
    t.insert("HexSideLength".into(), hex_side_length.encode_field());
}

/// The `TintPalette` value: one sRGBA array per palette color.
#[cfg(any(feature = "authoring", test))]
fn palette_value(palette: &[Color]) -> acacia_binary::Value {
    acacia_binary::Value::Array(palette.iter().map(DescriptorField::encode_field).collect())
}

/// Read the optional `TintPalette` field, empty when absent.
fn parse_tint_palette_field(t: &acacia_binary::Table) -> Result<Vec<Color>, NodeError> {
    let Some(value) = t.get("TintPalette") else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| field_error(SCHEMA_NAME, "TintPalette", "must be an array of colors"))?;
    items
        .iter()
        .map(|item| Color::decode_field(SCHEMA_NAME, "TintPalette", item))
        .collect()
}

/// The value at `key`, or `default` when the table has none.
fn field<T: DescriptorField>(table: &acacia_binary::Table, key: &str, default: T) -> Result<T, NodeError> {
    table
        .get(key)
        .map_or(Ok(default), |value| T::decode_field(SCHEMA_NAME, key, value))
}

impl DescriptorField for TilemapProjection {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec![
            "Orthogonal".to_string(),
            "Isometric".to_string(),
            "Staggered".to_string(),
            "Hexagonal".to_string(),
        ])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Orthogonal => "Orthogonal",
                Self::Isometric => "Isometric",
                Self::Staggered => "Staggered",
                Self::Hexagonal => "Hexagonal",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("Orthogonal") => Ok(Self::Orthogonal),
            Some("Isometric") => Ok(Self::Isometric),
            Some("Staggered") => Ok(Self::Staggered),
            Some("Hexagonal") => Ok(Self::Hexagonal),
            _ => Err(field_error(
                component,
                field,
                "must be Orthogonal, Isometric, Staggered or Hexagonal",
            )),
        }
    }
}

#[cfg(test)]
#[path = "tests/tilemap_serde/mod.rs"]
mod tests;

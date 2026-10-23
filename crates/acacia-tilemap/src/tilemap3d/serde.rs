//! `NodeComponentDescriptor` registration for [`Tilemap3D`].
//!
//! ```toml
//! [node.components.Tilemap3D]
//! Tileset = "<tileset3d id>"
//! TileData = "<tiledata3d id>"
//! CellSizeX = 1.0
//! CellSizeY = 1.0
//! CellSizeZ = 1.0
//! TileAnchorX = 0.5
//! TileAnchorY = 0.5
//! TileAnchorZ = 0.5
//! CastShadows = true
//! ```
//!
//! Every key is optional and takes the [`Tilemap3D::new`] value. Vectors are
//! split per axis like the other node descriptors. The cells live in the
//! `TileData` asset, which hydration copies in once it loads.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_core::{Asset, AssetId, ComponentTypeId};
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, Handle};
use acacia_node::node_component::{expect_table, field_error};
use acacia_node::{DescriptorField, NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use glam::Vec3;

use super::cells::TileData3D;
use super::tilemap::Tilemap3D;
use super::tileset::Tileset3D;

const SCHEMA_NAME: &str = "Tilemap3D";
const DESCRIPTOR_KEY: &str = "acacia.tilemap.Tilemap3D";
const AXES: [&str; 3] = ["X", "Y", "Z"];

pub fn register_tilemap3d_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let table = expect_table(value, SCHEMA_NAME)?;
        let defaults = Tilemap3D::new();
        let tileset_id = field(table, "Tileset", AssetId::NIL)?;
        let tile_data_id = field(table, "TileData", AssetId::NIL)?;
        let cell_size = vec3_field(table, "CellSize", defaults.cell_size())?;
        let tile_anchor = vec3_field(table, "TileAnchor", defaults.tile_anchor())?;
        let cast_shadows = field(table, "CastShadows", defaults.cast_shadows())?;

        let mut tilemap = defaults;
        tilemap
            .set_cell_size(cell_size)
            .map_err(|error| field_error(SCHEMA_NAME, "CellSize", error.to_string()))?;
        tilemap
            .set_tile_anchor(tile_anchor)
            .map_err(|error| field_error(SCHEMA_NAME, "TileAnchor", error.to_string()))?;
        tilemap.set_cast_shadows(cast_shadows);
        // Start loading through the server when one is wired, so the tileset's
        // meshes and the cells arrive; a bare handle keeps fixtures that fill
        // handles themselves working.
        tilemap.set_tileset(load_handle::<Tileset3D>(world, tileset_id));
        tilemap.set_tile_data(load_handle::<TileData3D>(world, tile_data_id));
        world.add_component(entity, tilemap);
        Ok(())
    });

    let mut cd = desc::component_descriptor!(
        desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
        SCHEMA_NAME,
        "Tilemap3D",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(desc::EditorIcons::SQUARES_2X2);
    cd.fields.push(desc::field_descriptor!(
        "Tileset",
        "Tileset",
        <Handle<Tileset3D> as DescriptorField>::descriptor_field_type(),
    ));
    cd.fields.push(desc::field_descriptor!(
        "TileData",
        "Tile Data",
        <Handle<TileData3D> as DescriptorField>::descriptor_field_type(),
    ));
    for axis in AXES {
        cd.fields.push(desc::field_descriptor!(
            format!("CellSize{axis}"),
            format!("Cell Size {axis}"),
            desc::FieldType::F32,
        ));
    }
    for axis in AXES {
        cd.fields.push(desc::field_descriptor!(
            format!("TileAnchor{axis}"),
            format!("Tile Anchor {axis}"),
            desc::FieldType::F32,
        ));
    }
    cd.fields.push(desc::field_descriptor!(
        "CastShadows",
        "Cast Shadows",
        desc::FieldType::Bool,
    ));

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        SCHEMA_NAME,
        cd,
        ComponentTypeId::of::<Tilemap3D>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", feature = "tilemap3d-authoring", test))]
    let descriptor = {
        let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
            Ok(world
                .get_component::<Tilemap3D>(entity)
                .map(|tilemap| acacia_binary::Value::Table(encode(&tilemap))))
        });
        let default_fn: acacia_node::DefaultFn =
            Arc::new(|| Ok(acacia_binary::Value::Table(encode(&Tilemap3D::new()))));
        descriptor.with_authoring(serialize_fn, Some(default_fn))
    };
    registry.register_custom(descriptor);
}

#[cfg(any(feature = "authoring", feature = "tilemap3d-authoring", test))]
fn encode(tilemap: &Tilemap3D) -> Table {
    let mut table = Table::new();
    table.insert("Tileset".into(), tilemap.tileset().encode_field());
    table.insert("TileData".into(), tilemap.tile_data().encode_field());
    for (name, value) in [
        ("CellSize", tilemap.cell_size()),
        ("TileAnchor", tilemap.tile_anchor()),
    ] {
        for (axis, component) in AXES.iter().zip(value.to_array()) {
            table.insert(format!("{name}{axis}"), component.encode_field());
        }
    }
    table.insert("CastShadows".into(), tilemap.cast_shadows().encode_field());
    table
}

/// The value at `key`, or `default` when the table has none.
fn field<T: DescriptorField>(table: &Table, key: &str, default: T) -> Result<T, NodeError> {
    table.get(key).map_or(Ok(default), |value| {
        T::decode_field(SCHEMA_NAME, key, value)
    })
}

/// The vector split over `{name}X`, `{name}Y` and `{name}Z`, each axis
/// falling back to `default`'s.
fn vec3_field(table: &Table, name: &str, default: Vec3) -> Result<Vec3, NodeError> {
    let mut value = default.to_array();
    for (axis, component) in AXES.iter().zip(&mut value) {
        *component = field(table, &format!("{name}{axis}"), *component)?;
    }
    Ok(Vec3::from_array(value))
}

fn load_handle<T: Asset>(world: &World, id: AssetId) -> Handle<T> {
    if id == AssetId::NIL {
        return Handle::new(id);
    }
    match world.get_resource::<AssetServer>().as_deref() {
        Some(server) => server.load::<T>(id),
        None => Handle::new(id),
    }
}

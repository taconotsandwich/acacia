//! FFI exports for the `Tilemap2D` 2D component.
//!
//! Scripts read and write cells (`acacia_tilemap_get_tile` /
//! `acacia_tilemap_set_tile`) and the cell bounds that grow with them,
//! query collision and tile properties off the tilemap's loaded
//! [`Tileset`](acacia_tilemap::Tileset), and convert between world space and grid
//! cells through the same projection math the renderer and the collider
//! generator use. Tile ids cross the boundary as `i32` with `-1`
//! meaning "empty cell". The managed `TileData` codec decodes, edits and
//! encodes `TileData` asset bytes through generational `u64` handles.
//!
//! This crate owns the tilemap domain's `#[unsafe(no_mangle)] extern "C"` exports. The
//! descriptors they are generated from live beside them in `api/tilemap.toml`,
//! registered with acacia-bindgen through `API_SOURCE_DIRS`. The table below
//! is the domain's side of the [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/ffi.rs` asserts it names every export this crate
//! declares.

mod common;
mod component_probe;
pub mod overlays;

mod tile_data_table;
pub(crate) use tile_data_table::TileDataTable;

mod codec;
pub use codec::{
    acacia_tilemap_tile_data_compress_bounds, acacia_tilemap_tile_data_decode,
    acacia_tilemap_tile_data_dispose, acacia_tilemap_tile_data_encode,
    acacia_tilemap_tile_data_get_cell_bounds, acacia_tilemap_tile_data_get_tile,
    acacia_tilemap_tile_data_new, acacia_tilemap_tile_data_resize_bounds,
    acacia_tilemap_tile_data_set_tile,
};

mod cells;
pub use cells::{
    acacia_tilemap_cell_has_collision, acacia_tilemap_cell_has_navigation,
    acacia_tilemap_compress_bounds, acacia_tilemap_get_cell_bounds, acacia_tilemap_get_projection,
    acacia_tilemap_get_tile, acacia_tilemap_resize_bounds, acacia_tilemap_set_tile,
    acacia_tilemap_tile_has_collision, acacia_tilemap_tile_has_navigation,
};

mod properties;
pub use properties::{
    acacia_tilemap_tile_property_bool, acacia_tilemap_tile_property_f64,
    acacia_tilemap_tile_property_i64, acacia_tilemap_tile_property_string,
};

mod coordinates;
pub use coordinates::{acacia_tilemap_tile_to_world, acacia_tilemap_world_to_tile};

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        component_probe::exists,
    );
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "tilemap",
    exports: [
        acacia_tilemap_cell_has_collision,
        acacia_tilemap_cell_has_navigation,
        acacia_tilemap_compress_bounds,
        acacia_tilemap_get_cell_bounds,
        acacia_tilemap_get_projection,
        acacia_tilemap_get_tile,
        acacia_tilemap_resize_bounds,
        acacia_tilemap_set_tile,
        acacia_tilemap_tile_data_compress_bounds,
        acacia_tilemap_tile_data_decode,
        acacia_tilemap_tile_data_dispose,
        acacia_tilemap_tile_data_encode,
        acacia_tilemap_tile_data_get_cell_bounds,
        acacia_tilemap_tile_data_get_tile,
        acacia_tilemap_tile_data_new,
        acacia_tilemap_tile_data_resize_bounds,
        acacia_tilemap_tile_data_set_tile,
        acacia_tilemap_tile_has_collision,
        acacia_tilemap_tile_has_navigation,
        acacia_tilemap_tile_property_bool,
        acacia_tilemap_tile_property_f64,
        acacia_tilemap_tile_property_i64,
        acacia_tilemap_tile_property_string,
        acacia_tilemap_tile_to_world,
        acacia_tilemap_world_to_tile,
    ],
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

#[cfg(test)]
#[path = "tests/overlays.rs"]
mod overlay_tests;

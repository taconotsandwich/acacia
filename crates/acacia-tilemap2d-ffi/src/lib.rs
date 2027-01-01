//! FFI exports for the `Tilemap2D` 2D component.
//!
//! Scripts read and write cells (`acacia_tilemap2d_get_tile` /
//! `acacia_tilemap2d_set_tile`) and the cell bounds that grow with them,
//! read and set the cell layout, query collision and tile properties off the
//! tilemap's loaded [`Tileset2D`](acacia_tilemap::Tileset2D), and convert
//! between world or tilemap-local space and grid cells through the same
//! projection math the renderer and the collider generator use. Tile ids cross the boundary as `i32` with `-1`
//! meaning "empty cell", a cell's flips as a `u8` of flip bits and its tint
//! palette index as a `u8`; the tint palette and layer color cross as sRGB
//! `Color`s. The managed `TileData2D` codec decodes, edits and
//! encodes `TileData2D` asset bytes through generational `u64` handles.
//!
//! This crate owns the tilemap domain's `#[unsafe(no_mangle)] extern "C"` exports. The
//! descriptors they are generated from live beside them in `api/tilemap.toml`,
//! registered with acacia-bindgen through `API_SOURCE_DIRS`. The table below
//! is the domain's side of the [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/ffi.rs` asserts it names every export this crate
//! declares.

mod common;
mod component_probe;
mod errors;
pub use errors::acacia_tilemap2d_last_error;
pub mod overlays;

mod auto_tile;
pub use auto_tile::{
    acacia_tilemap2d_erase_auto_tile, acacia_tilemap2d_erase_auto_tiles, acacia_tilemap2d_get_auto_tile_seed,
    acacia_tilemap2d_set_auto_tile, acacia_tilemap2d_set_auto_tile_seed, acacia_tilemap2d_set_auto_tiles,
};

mod codec;
pub use codec::{
    acacia_tilemap2d_tile_data_compress_bounds, acacia_tilemap2d_tile_data_decode, acacia_tilemap2d_tile_data_dispose,
    acacia_tilemap2d_tile_data_encode, acacia_tilemap2d_tile_data_get_cell_bounds, acacia_tilemap2d_tile_data_get_tile,
    acacia_tilemap2d_tile_data_new, acacia_tilemap2d_tile_data_resize_bounds, acacia_tilemap2d_tile_data_set_tile,
};

mod cells;
pub use cells::{
    acacia_tilemap2d_cell_has_collision, acacia_tilemap2d_cell_has_navigation, acacia_tilemap2d_compress_bounds,
    acacia_tilemap2d_get_cell_bounds, acacia_tilemap2d_get_tile, acacia_tilemap2d_instance_at,
    acacia_tilemap2d_resize_bounds, acacia_tilemap2d_set_tile, acacia_tilemap2d_tile_has_collision,
    acacia_tilemap2d_tile_has_navigation,
};

mod layout;
pub use layout::{
    acacia_tilemap2d_get_hex_side_length, acacia_tilemap2d_get_projection, acacia_tilemap2d_get_stagger_axis,
    acacia_tilemap2d_get_stagger_index, acacia_tilemap2d_set_hex_side_length, acacia_tilemap2d_set_projection,
    acacia_tilemap2d_set_stagger_axis, acacia_tilemap2d_set_stagger_index,
};

mod properties;
pub use properties::{
    acacia_tilemap2d_tile_property_bool, acacia_tilemap2d_tile_property_f64, acacia_tilemap2d_tile_property_i64,
    acacia_tilemap2d_tile_property_string,
};

mod coordinates;
pub use coordinates::{
    acacia_tilemap2d_local_to_tile, acacia_tilemap2d_neighbors, acacia_tilemap2d_tile_to_local,
    acacia_tilemap2d_tile_to_world, acacia_tilemap2d_world_to_tile,
};

mod tint;
pub use tint::{
    acacia_tilemap2d_get_color, acacia_tilemap2d_get_tint_palette, acacia_tilemap2d_set_color,
    acacia_tilemap2d_set_tint, acacia_tilemap2d_set_tint_palette,
};

pub fn register() {
    struct Package;
    acacia_scripting_core::requested_assets::register::<Package>(&[
        "acacia.tilemap.animationclip",
        "acacia.tilemap.tiledata",
        "acacia.tilemap.tileset",
    ]);
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "tilemap",
    exports: [
        acacia_tilemap2d_cell_has_collision,
        acacia_tilemap2d_cell_has_navigation,
        acacia_tilemap2d_compress_bounds,
        acacia_tilemap2d_erase_auto_tile,
        acacia_tilemap2d_erase_auto_tiles,
        acacia_tilemap2d_get_auto_tile_seed,
        acacia_tilemap2d_get_cell_bounds,
        acacia_tilemap2d_get_color,
        acacia_tilemap2d_get_hex_side_length,
        acacia_tilemap2d_get_projection,
        acacia_tilemap2d_get_stagger_axis,
        acacia_tilemap2d_get_stagger_index,
        acacia_tilemap2d_get_tile,
        acacia_tilemap2d_get_tint_palette,
        acacia_tilemap2d_instance_at,
        acacia_tilemap2d_last_error,
        acacia_tilemap2d_local_to_tile,
        acacia_tilemap2d_neighbors,
        acacia_tilemap2d_resize_bounds,
        acacia_tilemap2d_set_auto_tile,
        acacia_tilemap2d_set_auto_tile_seed,
        acacia_tilemap2d_set_auto_tiles,
        acacia_tilemap2d_set_color,
        acacia_tilemap2d_set_hex_side_length,
        acacia_tilemap2d_set_projection,
        acacia_tilemap2d_set_stagger_axis,
        acacia_tilemap2d_set_stagger_index,
        acacia_tilemap2d_set_tile,
        acacia_tilemap2d_set_tint,
        acacia_tilemap2d_set_tint_palette,
        acacia_tilemap2d_tile_data_compress_bounds,
        acacia_tilemap2d_tile_data_decode,
        acacia_tilemap2d_tile_data_dispose,
        acacia_tilemap2d_tile_data_encode,
        acacia_tilemap2d_tile_data_get_cell_bounds,
        acacia_tilemap2d_tile_data_get_tile,
        acacia_tilemap2d_tile_data_new,
        acacia_tilemap2d_tile_data_resize_bounds,
        acacia_tilemap2d_tile_data_set_tile,
        acacia_tilemap2d_tile_has_collision,
        acacia_tilemap2d_tile_has_navigation,
        acacia_tilemap2d_tile_property_bool,
        acacia_tilemap2d_tile_property_f64,
        acacia_tilemap2d_tile_property_i64,
        acacia_tilemap2d_tile_property_string,
        acacia_tilemap2d_tile_to_local,
        acacia_tilemap2d_tile_to_world,
        acacia_tilemap2d_world_to_tile,
    ],
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

#[cfg(test)]
#[path = "tests/overlays.rs"]
mod overlay_tests;

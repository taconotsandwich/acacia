//! FFI exports for the `Tilemap3D` component and the `TileData3D` codec.
//!
//! Scripts read and write cells (`acacia_tilemap3d_get_tile` /
//! `acacia_tilemap3d_set_tile`) and the cell bounds that grow with them,
//! change the tilemap-wide settings, query collision and tile properties
//! off the tilemap's loaded
//! [`Tileset3D`](acacia_tilemap3d::Tileset3D), and convert
//! between cell, local and world space through the same math the renderer
//! and the chunk colliders use. Cells cross the boundary as three `i32`s,
//! tile ids as `i32` with `-1` meaning "empty cell", and orientations as
//! their `u8` index. The managed `TileData3D` codec decodes, edits and
//! encodes `TileData3D` asset bytes through generational `u64` handles.
//!
//! This crate owns the `tilemap3d` domain's `#[unsafe(no_mangle)]
//! extern "C"` exports. The descriptors they are generated from live beside
//! them in `api/tilemap3d.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The table below is the domain's side of the
//! [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/tilemap3d_ffi.rs` asserts it names every export this
//! crate declares.

mod common;
mod component_probe;
mod errors;
pub use errors::acacia_tilemap3d_last_error;
mod pending;

mod auto_tile;
pub use auto_tile::{
    acacia_tilemap3d_erase_auto_tile, acacia_tilemap3d_erase_auto_tiles, acacia_tilemap3d_set_auto_tile,
    acacia_tilemap3d_set_auto_tiles,
};

mod cells;
pub use cells::{
    acacia_tilemap3d_box_fill, acacia_tilemap3d_clear_all_cells, acacia_tilemap3d_compress_bounds,
    acacia_tilemap3d_get_cell_bounds, acacia_tilemap3d_get_tile, acacia_tilemap3d_get_used_cell_count,
    acacia_tilemap3d_get_used_cells, acacia_tilemap3d_get_used_cells_by_tile, acacia_tilemap3d_instance_at,
    acacia_tilemap3d_resize_bounds, acacia_tilemap3d_set_tile,
};

mod codec;
pub use codec::{
    acacia_tilemap3d_tile_data_box_fill, acacia_tilemap3d_tile_data_compress_bounds, acacia_tilemap3d_tile_data_decode,
    acacia_tilemap3d_tile_data_dispose, acacia_tilemap3d_tile_data_encode, acacia_tilemap3d_tile_data_get_cell_bounds,
    acacia_tilemap3d_tile_data_get_tile, acacia_tilemap3d_tile_data_get_used_cell_count,
    acacia_tilemap3d_tile_data_get_used_cells, acacia_tilemap3d_tile_data_new, acacia_tilemap3d_tile_data_raycast,
    acacia_tilemap3d_tile_data_resize_bounds, acacia_tilemap3d_tile_data_set_tile,
};

mod coordinates;
pub use coordinates::{
    acacia_tilemap3d_local_to_tile, acacia_tilemap3d_neighbors, acacia_tilemap3d_raycast,
    acacia_tilemap3d_tile_to_local, acacia_tilemap3d_tile_to_world, acacia_tilemap3d_world_to_tile,
};

mod properties;
pub use properties::{
    acacia_tilemap3d_cell_has_collision, acacia_tilemap3d_tile_has_collision, acacia_tilemap3d_tile_property_bool,
    acacia_tilemap3d_tile_property_f64, acacia_tilemap3d_tile_property_i64, acacia_tilemap3d_tile_property_string,
};

mod settings;
pub use settings::{
    acacia_tilemap3d_get_auto_tile_seed, acacia_tilemap3d_get_cell_layout, acacia_tilemap3d_get_cell_size,
    acacia_tilemap3d_get_hex_side_length, acacia_tilemap3d_get_receive_shadows,
    acacia_tilemap3d_get_shadow_casting_mode, acacia_tilemap3d_get_stagger_axis, acacia_tilemap3d_get_stagger_index,
    acacia_tilemap3d_get_tile_anchor, acacia_tilemap3d_set_auto_tile_seed, acacia_tilemap3d_set_cell_layout,
    acacia_tilemap3d_set_cell_size, acacia_tilemap3d_set_hex_side_length, acacia_tilemap3d_set_receive_shadows,
    acacia_tilemap3d_set_shadow_casting_mode, acacia_tilemap3d_set_stagger_axis, acacia_tilemap3d_set_stagger_index,
    acacia_tilemap3d_set_tile_anchor,
};

pub fn register() {
    struct Package;
    acacia_scripting_core::requested_assets::register::<Package>(&[
        "acacia.tilemap.tileset3d",
        "acacia.tilemap.tiledata3d",
    ]);
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "tilemap3d",
    exports: [
        acacia_tilemap3d_box_fill,
        acacia_tilemap3d_cell_has_collision,
        acacia_tilemap3d_clear_all_cells,
        acacia_tilemap3d_compress_bounds,
        acacia_tilemap3d_erase_auto_tile,
        acacia_tilemap3d_erase_auto_tiles,
        acacia_tilemap3d_get_auto_tile_seed,
        acacia_tilemap3d_get_cell_bounds,
        acacia_tilemap3d_get_cell_layout,
        acacia_tilemap3d_get_cell_size,
        acacia_tilemap3d_get_hex_side_length,
        acacia_tilemap3d_get_receive_shadows,
        acacia_tilemap3d_get_shadow_casting_mode,
        acacia_tilemap3d_get_stagger_axis,
        acacia_tilemap3d_get_stagger_index,
        acacia_tilemap3d_get_tile,
        acacia_tilemap3d_get_tile_anchor,
        acacia_tilemap3d_get_used_cell_count,
        acacia_tilemap3d_get_used_cells,
        acacia_tilemap3d_get_used_cells_by_tile,
        acacia_tilemap3d_instance_at,
        acacia_tilemap3d_last_error,
        acacia_tilemap3d_local_to_tile,
        acacia_tilemap3d_neighbors,
        acacia_tilemap3d_raycast,
        acacia_tilemap3d_resize_bounds,
        acacia_tilemap3d_set_auto_tile,
        acacia_tilemap3d_set_auto_tile_seed,
        acacia_tilemap3d_set_auto_tiles,
        acacia_tilemap3d_set_cell_layout,
        acacia_tilemap3d_set_cell_size,
        acacia_tilemap3d_set_hex_side_length,
        acacia_tilemap3d_set_receive_shadows,
        acacia_tilemap3d_set_shadow_casting_mode,
        acacia_tilemap3d_set_stagger_axis,
        acacia_tilemap3d_set_stagger_index,
        acacia_tilemap3d_set_tile,
        acacia_tilemap3d_set_tile_anchor,
        acacia_tilemap3d_tile_data_box_fill,
        acacia_tilemap3d_tile_data_compress_bounds,
        acacia_tilemap3d_tile_data_decode,
        acacia_tilemap3d_tile_data_dispose,
        acacia_tilemap3d_tile_data_encode,
        acacia_tilemap3d_tile_data_get_cell_bounds,
        acacia_tilemap3d_tile_data_get_tile,
        acacia_tilemap3d_tile_data_get_used_cell_count,
        acacia_tilemap3d_tile_data_get_used_cells,
        acacia_tilemap3d_tile_data_new,
        acacia_tilemap3d_tile_data_raycast,
        acacia_tilemap3d_tile_data_resize_bounds,
        acacia_tilemap3d_tile_data_set_tile,
        acacia_tilemap3d_tile_has_collision,
        acacia_tilemap3d_tile_property_bool,
        acacia_tilemap3d_tile_property_f64,
        acacia_tilemap3d_tile_property_i64,
        acacia_tilemap3d_tile_property_string,
        acacia_tilemap3d_tile_to_local,
        acacia_tilemap3d_tile_to_world,
        acacia_tilemap3d_world_to_tile,
    ],
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

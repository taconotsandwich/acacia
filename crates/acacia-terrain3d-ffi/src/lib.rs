//! FFI exports for the 3D heightmap terrain acacia-terrain owns.
//!
//! Wraps the entity-aware queries
//! that scripts need at runtime: height sampling, normal sampling,
//! hole-mask probes, the cached `Terrain3D` configuration accessors, and
//! the script-settable clipmap, collision and streaming settings.
//!
//! ## Shape
//!
//! Every exported function takes an `FfiEntity` identifying the
//! terrain root entity (the one carrying the
//! [`Terrain3D`](acacia_terrain::Terrain3D) component). The FFI walks the
//! entity's children (each with a [`TerrainTile`](acacia_terrain::TerrainTile)
//! component) and assembles `tile_lookup` closures for status-returning
//! terrain queries. Height sampling never exposes the terrain collider's
//! internal hole sentinel over the C# API.
//!
//! This crate owns the terrain domain's `#[unsafe(no_mangle)] extern "C"` exports.
//! The descriptors they are generated from live beside them in
//! `api/terrain.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The table below is the domain's side of the
//! [`acacia_scripting_core::domain_ffi`] contract: `tests/integration/main.rs`
//! asserts it names every export this crate declares.

mod component_probe;

mod errors;
pub use errors::{acacia_terrain3d_last_error, acacia_terrain3d_tile_last_error};

mod queries;
pub use queries::{
    acacia_terrain3d_is_hole, acacia_terrain3d_raycast, acacia_terrain3d_sample_normal, acacia_terrain3d_sample_splat,
    acacia_terrain3d_try_sample_height,
};

mod metadata;
pub use metadata::{
    acacia_terrain3d_get_grid_size, acacia_terrain3d_get_height_range, acacia_terrain3d_get_layer_count,
    acacia_terrain3d_get_physics, acacia_terrain3d_get_resolutions, acacia_terrain3d_get_tile_world_size,
};

mod settings;
pub use settings::{acacia_terrain3d_get_settings, acacia_terrain3d_set_settings};

mod tile_content;

pub use tile_content::{
    acacia_terrain3d_create_tile, acacia_terrain3d_get_tile_state, acacia_terrain3d_read_heights,
    acacia_terrain3d_release_tile, acacia_terrain3d_update_tile, acacia_terrain3d_write_heights,
};

pub fn register() {
    struct Package;
    acacia_scripting_core::requested_assets::register::<Package>(&[
        "acacia.terrain.terraindata",
        "acacia.terrain.tiledata",
    ]);
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "terrain",
    exports: [
        acacia_terrain3d_create_tile,
        acacia_terrain3d_get_grid_size,
        acacia_terrain3d_get_height_range,
        acacia_terrain3d_get_layer_count,
        acacia_terrain3d_get_physics,
        acacia_terrain3d_get_resolutions,
        acacia_terrain3d_get_settings,
        acacia_terrain3d_get_tile_state,
        acacia_terrain3d_get_tile_world_size,
        acacia_terrain3d_is_hole,
        acacia_terrain3d_last_error,
        acacia_terrain3d_raycast,
        acacia_terrain3d_read_heights,
        acacia_terrain3d_release_tile,
        acacia_terrain3d_sample_normal,
        acacia_terrain3d_sample_splat,
        acacia_terrain3d_set_settings,
        acacia_terrain3d_tile_last_error,
        acacia_terrain3d_try_sample_height,
        acacia_terrain3d_update_tile,
        acacia_terrain3d_write_heights,
    ],
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

pub mod ffi_types {
    include!("ffi_types_terrain3d.rs");
}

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
//! ## Authoring (write-side) FFI
//!
//! The `acacia_terrain3d_editor_*` exports wrap [`acacia_terrain::authoring`]'s
//! [`RaiseTool`](acacia_terrain::authoring::RaiseTool),
//! [`LowerTool`](acacia_terrain::authoring::LowerTool),
//! [`SmoothTool`](acacia_terrain::authoring::SmoothTool),
//! [`FlattenTool`](acacia_terrain::authoring::FlattenTool),
//! [`PaintTool`](acacia_terrain::authoring::PaintTool), and
//! [`HoleTool`](acacia_terrain::authoring::HoleTool). They mutate
//! the per-tile [`TerrainTileData`](acacia_terrain::TerrainTileData) asset and mark
//! the parent [`TerrainTile`](acacia_terrain::TerrainTile) component's
//! `dirty_region` so the upload system streams the affected
//! sub-rectangle to the GPU on the next tick. C# editor code in
//! `dotnet/Acacia/Engine/Terrain3D/TerrainEditor.cs` calls these via
//! `NativeMethodsTerrain.cs`. They are compiled only when this crate's
//! `authoring` feature is on, which acacia-script-cs selects through its
//! `internal-terrain-authoring` feature for the editor runtime and a shipped
//! game build does not.
//!
//! ### Mutation model: clone-and-replace
//!
//! `Handle<TerrainTileData>` stores its asset behind an
//! `arc_swap::ArcSwapOption<TerrainTileData>` so reads are
//! lock-free. There is no in-place mutation API — callers clone the
//! current `Arc<TerrainTileData>`, mutate the clone, and atomically
//! swap it back in via `Handle::reload_with`. The authoring tools
//! take `&mut TerrainTileData`, so each editor stroke step clones
//! the tile's data, runs the tool, and reloads. The upload system
//! reads the swapped-in value via the same handle on the next tick.
//!
//! This crate owns the terrain domain's `#[unsafe(no_mangle)] extern "C"` exports.
//! The descriptors they are generated from live beside them in
//! `api/terrain.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The table below is the domain's side of the
//! [`acacia_scripting_core::domain_ffi`] contract: `tests/integration/main.rs`
//! asserts it names every export this crate declares.

mod component_probe;

mod queries;
pub use queries::{
    acacia_terrain3d_is_hole, acacia_terrain3d_raycast, acacia_terrain3d_sample_normal, acacia_terrain3d_sample_splat,
    acacia_terrain3d_try_sample_height,
};

#[cfg(feature = "authoring")]
mod editor;
#[cfg(feature = "authoring")]
pub use editor::{
    acacia_terrain3d_editor_add_height, acacia_terrain3d_editor_flatten, acacia_terrain3d_editor_paint,
    acacia_terrain3d_editor_set_height, acacia_terrain3d_editor_set_hole, acacia_terrain3d_editor_smooth,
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
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "terrain",
    exports: [
        acacia_terrain3d_create_tile,
        #[cfg(feature = "authoring")]
        acacia_terrain3d_editor_add_height,
        #[cfg(feature = "authoring")]
        acacia_terrain3d_editor_flatten,
        #[cfg(feature = "authoring")]
        acacia_terrain3d_editor_paint,
        #[cfg(feature = "authoring")]
        acacia_terrain3d_editor_set_height,
        #[cfg(feature = "authoring")]
        acacia_terrain3d_editor_set_hole,
        #[cfg(feature = "authoring")]
        acacia_terrain3d_editor_smooth,
        acacia_terrain3d_get_grid_size,
        acacia_terrain3d_get_height_range,
        acacia_terrain3d_get_layer_count,
        acacia_terrain3d_get_physics,
        acacia_terrain3d_get_resolutions,
        acacia_terrain3d_get_settings,
        acacia_terrain3d_get_tile_state,
        acacia_terrain3d_get_tile_world_size,
        acacia_terrain3d_is_hole,
        acacia_terrain3d_raycast,
        acacia_terrain3d_read_heights,
        acacia_terrain3d_release_tile,
        acacia_terrain3d_sample_normal,
        acacia_terrain3d_sample_splat,
        acacia_terrain3d_set_settings,
        acacia_terrain3d_try_sample_height,
        acacia_terrain3d_update_tile,
        acacia_terrain3d_write_heights,
    ],
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

#[cfg(feature = "test-support")]
pub mod test_support {
    pub use acacia_terrain::{
        HoleMask, StreamingConfig, Terrain3D, TerrainData, TerrainStreamingSource, TerrainTile, TerrainTileData,
        TileState,
    };
}

pub mod ffi_types {
    include!("ffi_types_terrain3d.rs");
}

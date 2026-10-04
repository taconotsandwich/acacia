//! The crate's one integration test binary.

mod advanced_graph;
mod advanced_plugin;
mod authored_merge;
mod failure_overlapping_decals;
mod failure_ssao_without_lighting;
mod failure_zero_froxel_grid;
#[cfg(feature = "shader-authoring")]
mod lighting_ibl_variant;
mod snapshot_lod_dither;
mod snapshot_render_graph_topology;
mod sort_key_round_trip;

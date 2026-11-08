//! The crate's one integration test binary.

mod area_modifier_bake;
mod bake_progress;
mod bake_tiled;
mod baking_end_to_end;
mod baking_smoke;
mod binary_format;
#[cfg(feature = "ffi")]
mod ffi;
#[cfg(feature = "test-fixtures")]
mod ffi_test_fixtures;
mod incremental_rebake;
mod multi_agent_type_bake;
mod obstacle_carving_3d;
mod obstacle_carving_retriangulation;
mod obstacle_carving_static;
mod off_mesh_link_bake_input;
mod pathfind_async;
mod pathfind_hand_authored;
mod pathfind_hierarchical;
mod pathfind_phase_gate;
mod stress_pathological;
mod stress_proptest;
mod tile_streaming;
mod tiled_navmesh;

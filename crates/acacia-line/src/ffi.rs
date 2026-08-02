//! FFI exports for the `LineRenderer3D` and `TrailRenderer3D` components.
//!
//! Scripts drive the two ribbon renderers this crate owns: the line renderer's
//! point list, widths, colours, joint tessellation and texture mapping, and the
//! trail renderer's lifetime, sampling distance, taper and emission state. Both
//! setters defer during script dispatch the same way every other component
//! setter does, through
//! [`script_commands::push_world_command`](acacia_scripting_core::script_commands::push_world_command),
//! with the line renderer's point list read back through a byte overlay so a
//! script observes its own pending writes.
//!
//! This crate owns the line and trail domains' `#[no_mangle] extern "C"`
//! exports. The descriptors they are generated from live beside them in
//! `api/line_renderer.toml` and `api/trail_renderer.toml`, registered with
//! acacia-bindgen through `API_SOURCE_DIRS`. The table below is the crate's
//! side of the [`acacia_scripting_core::domain_ffi`] contract: `tests/ffi.rs`
//! asserts it names every export this crate declares. Both descriptor domains
//! share one table because the contract allows a crate exactly one.

mod line_renderer;
pub use line_renderer::{
    acacia_line_renderer3d_get_enabled, acacia_line_renderer3d_get_position,
    acacia_line_renderer3d_set_alignment, acacia_line_renderer3d_set_corner_vertices,
    acacia_line_renderer3d_set_enabled, acacia_line_renderer3d_set_end_cap_vertices,
    acacia_line_renderer3d_set_end_color, acacia_line_renderer3d_set_end_width,
    acacia_line_renderer3d_set_point_count, acacia_line_renderer3d_set_position,
    acacia_line_renderer3d_set_positions, acacia_line_renderer3d_set_start_color,
    acacia_line_renderer3d_set_start_width, acacia_line_renderer3d_set_texture_mode,
    acacia_line_renderer3d_set_use_world_space,
};

mod trail_renderer;
pub use trail_renderer::{
    acacia_trail_renderer3d_get_enabled, acacia_trail_renderer3d_set_autodestruct,
    acacia_trail_renderer3d_set_emitting, acacia_trail_renderer3d_set_enabled,
    acacia_trail_renderer3d_set_end_color, acacia_trail_renderer3d_set_end_width,
    acacia_trail_renderer3d_set_min_vertex_distance, acacia_trail_renderer3d_set_start_color,
    acacia_trail_renderer3d_set_start_width, acacia_trail_renderer3d_set_time,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "line",
    exports: [
        acacia_line_renderer3d_get_enabled,
        acacia_line_renderer3d_get_position,
        acacia_line_renderer3d_set_alignment,
        acacia_line_renderer3d_set_corner_vertices,
        acacia_line_renderer3d_set_enabled,
        acacia_line_renderer3d_set_end_cap_vertices,
        acacia_line_renderer3d_set_end_color,
        acacia_line_renderer3d_set_end_width,
        acacia_line_renderer3d_set_point_count,
        acacia_line_renderer3d_set_position,
        acacia_line_renderer3d_set_positions,
        acacia_line_renderer3d_set_start_color,
        acacia_line_renderer3d_set_start_width,
        acacia_line_renderer3d_set_texture_mode,
        acacia_line_renderer3d_set_use_world_space,
        acacia_trail_renderer3d_get_enabled,
        acacia_trail_renderer3d_set_autodestruct,
        acacia_trail_renderer3d_set_emitting,
        acacia_trail_renderer3d_set_enabled,
        acacia_trail_renderer3d_set_end_color,
        acacia_trail_renderer3d_set_end_width,
        acacia_trail_renderer3d_set_min_vertex_distance,
        acacia_trail_renderer3d_set_start_color,
        acacia_trail_renderer3d_set_start_width,
        acacia_trail_renderer3d_set_time,
    ],
}

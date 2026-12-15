//! FFI surface for [`acacia_navigation3d::bake::NavMeshBuilder3D`]. Lets C#
//! callers stage non-trivial bake input (multiple surfaces, obstacles, area
//! modifiers, off-mesh links) and then drive the existing
//! [`NavMeshBuilder3D::bake`] / [`NavMeshBuilder3D::bake_tiled`] pipelines.
//!
//! Builder instances are tracked in a process-global registry keyed by an
//! opaque non-zero `u64` handle, mirroring the tiled-navmesh
//! handle-registry convention in `crate::status`. The
//! registry uses a [`Mutex`]; lookups are short-lived so contention is
//! negligible. Each entry owns the builder by value -- builders are cheap
//! enough that `Clone` is acceptable, but the C# side never sees the
//! interior so it always reaches through the handle.
//!
//! Errors fall through to [`set_last_error`] in the same shape as the rest
//! of the navigation FFI: the call returns a failure sentinel (false / 0)
//! and the C# wrapper surfaces the error via the engine's standard
//! last-error buffer.

mod registry;

mod lifecycle;
pub use lifecycle::{acacia_nav3d_builder_clear, acacia_nav3d_builder_create, acacia_nav3d_builder_destroy};

mod inputs;
pub use inputs::{
    acacia_nav3d_builder_add_area_modifier, acacia_nav3d_builder_add_obstacle, acacia_nav3d_builder_add_off_mesh_link,
    acacia_nav3d_builder_add_surface, acacia_nav3d_builder_set_progress_callback,
};

mod bake;
pub use bake::{
    acacia_nav3d_bake_handle_destroy, acacia_nav3d_bake_handle_is_complete, acacia_nav3d_bake_handle_try_take,
    acacia_nav3d_builder_bake, acacia_nav3d_builder_bake_async, acacia_nav3d_builder_bake_tiled,
    acacia_nav3d_builder_rebake_region,
};

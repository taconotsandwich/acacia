mod common;
pub use common::{FfiMeshFilter, FfiMeshRenderer};
pub(crate) use common::{write_mesh_filter, write_mesh_renderer};

mod decal;
pub use decal::*;

mod billboard;
pub use billboard::*;

mod renderer;
pub use renderer::{
    acacia_mesh_renderer_get, acacia_mesh_renderer_set, acacia_mesh_renderer_set_color,
};

mod skinned;
#[cfg(all(test, feature = "acacia-animation3d"))]
use skinned::FFI_ERROR_I32;
pub use skinned::*;

mod filter;
pub use filter::{acacia_mesh_filter_get, acacia_mesh_filter_set};

#[cfg(test)]
#[path = "../tests/ffi/mesh_renderer/mod.rs"]
mod tests;

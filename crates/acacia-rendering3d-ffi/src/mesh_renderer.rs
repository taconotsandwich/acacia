mod common;
pub use common::{FfiGlobalIllumination, FfiMeshFilter, FfiMeshRef, FfiMeshRenderer, FfiShadowCastingMode};
pub(crate) use common::{
    decode_shadow_casting_mode, encode_shadow_casting_mode, write_mesh_filter, write_mesh_renderer,
};

mod decal;
pub(crate) use decal::write_decal;
pub use decal::{FfiDecal, acacia_decal_get, acacia_decal_set};

mod billboard;
pub(crate) use billboard::write_billboard_renderer;
pub use billboard::{FfiBillboardRenderer, acacia_billboard_renderer_get, acacia_billboard_renderer_set};

mod renderer;
pub use renderer::{acacia_mesh_renderer_get, acacia_mesh_renderer_set};

mod skinned;
pub use skinned::{
    acacia_skinned_mesh_renderer_clear_skinning, acacia_skinned_mesh_renderer_get_skin_influence_count,
    acacia_skinned_mesh_renderer_get_skin_matrix_count, acacia_skinned_mesh_renderer_set_skin_influences,
    acacia_skinned_mesh_renderer_set_skin_matrices,
};

mod filter;
pub use filter::{acacia_mesh_filter_get, acacia_mesh_filter_set};

#[cfg(test)]
#[path = "tests/mesh_renderer/mod.rs"]
mod tests;

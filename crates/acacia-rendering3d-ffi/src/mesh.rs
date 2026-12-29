//! Runtime meshes built from script-supplied geometry.
//!
//! * [`acacia_runtime_mesh_create`] / [`acacia_runtime_mesh_update`] /
//!   [`acacia_runtime_mesh_get_info`] / [`acacia_runtime_mesh_destroy`] /
//!   [`acacia_runtime_mesh_generate_normals`] back `RuntimeMesh` and
//!   `MeshData.GenerateNormals` over `RuntimeMeshRegistry` without touching
//!   `AssetServer`.

mod runtime_mesh;
pub use runtime_mesh::{
    acacia_runtime_mesh_create, acacia_runtime_mesh_destroy, acacia_runtime_mesh_generate_normals,
    acacia_runtime_mesh_get_info, acacia_runtime_mesh_update,
};

#[cfg(test)]
#[path = "tests/mesh/mod.rs"]
mod tests;

//! Script-created meshes: primitive helpers and runtime meshes.
//!
//! * [`acacia_mesh_create_primitive`] builds a built-in shape (cube, plane,
//!   sphere, capsule) and registers it under a UUID in `AssetServer`.
//! * [`acacia_runtime_mesh_create`] / [`acacia_runtime_mesh_update`] /
//!   [`acacia_runtime_mesh_get_info`] / [`acacia_runtime_mesh_destroy`] /
//!   [`acacia_runtime_mesh_generate_normals`] back `RuntimeMesh` and
//!   `MeshData.GenerateNormals` over `RuntimeMeshRegistry` without touching
//!   `AssetServer`.

use acacia_scripting_core::ffi::access::read_resource_optional;

use acacia_core::AssetId;

mod primitive;
pub use primitive::{
    PRIMITIVE_KIND_CAPSULE, PRIMITIVE_KIND_CUBE, PRIMITIVE_KIND_PLANE, PRIMITIVE_KIND_SPHERE,
    acacia_mesh_create_primitive,
};

mod runtime_mesh;
pub use runtime_mesh::{
    acacia_runtime_mesh_create, acacia_runtime_mesh_destroy, acacia_runtime_mesh_generate_normals,
    acacia_runtime_mesh_get_info, acacia_runtime_mesh_update,
};

/// The asset id for 16 UUID bytes (big-endian, matching `uuid::Uuid::as_bytes`).
fn asset_id(bytes: &[u8; 16]) -> AssetId {
    AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes))
}

#[cfg(test)]
#[path = "tests/mesh/mod.rs"]
mod tests;

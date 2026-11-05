//! Creation of mesh assets from script code.
//!
//! Two entry points sit side by side here:
//!
//! * [`acacia_mesh_create_primitive`] builds a built-in shape (cube, plane,
//!   sphere, capsule) with no caller-supplied geometry.
//! * [`acacia_mesh_create_from_data`] / [`acacia_mesh_update_from_data`] /
//!   [`acacia_mesh_release`] back the generic `Mesh.Create`/`Update`/`Release`
//!   C# surface: the caller feeds raw vertex channels and an index list, the
//!   engine derives the vertex format, computes bounds, encodes the ACM2 binary
//!   format, and registers the result with the world's [`AssetServer`] under a
//!   script-supplied [`AssetId`]. A `MeshFilter3D` referencing that id resolves
//!   and renders just like a mesh loaded from the asset catalog.
//!
//! `Update` routes through [`AssetServer::perform_reload`] so the existing
//! reload fan-out (GPU cache invalidation, frustum-cull bounds refresh) applies
//! with no extra wiring. `Release` drops the CPU asset entry and emits the
//! `Removed` event the GPU mesh cache already evicts on; using a released id
//! afterwards fails loudly.

use acacia_scripting_core::ffi::access::read_resource_optional;

use acacia_core::AssetId;

mod primitive;
pub use primitive::{
    PRIMITIVE_KIND_CAPSULE, PRIMITIVE_KIND_CUBE, PRIMITIVE_KIND_PLANE, PRIMITIVE_KIND_SPHERE,
    acacia_mesh_create_primitive,
};

mod data;
pub use data::{acacia_mesh_create_from_data, acacia_mesh_release, acacia_mesh_update_from_data};

/// Read 16 UUID bytes (big-endian, matching `uuid::Uuid::as_bytes`) at `ptr`.
///
/// # Safety
///
/// `ptr` must point to 16 readable bytes and must not be null.
pub(super) unsafe fn asset_id_from_ptr(ptr: *const u8) -> AssetId {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, 16) };
    AssetId::from_uuid(uuid::Uuid::from_bytes(bytes.try_into().unwrap()))
}

#[cfg(test)]
#[path = "../tests/ffi/mesh/mod.rs"]
mod tests;

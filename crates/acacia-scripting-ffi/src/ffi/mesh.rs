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

/// The asset id for 16 UUID bytes (big-endian, matching `uuid::Uuid::as_bytes`).
fn asset_id(bytes: &[u8; 16]) -> AssetId {
    AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes))
}

#[cfg(test)]
#[path = "../tests/ffi/mesh/mod.rs"]
mod tests;

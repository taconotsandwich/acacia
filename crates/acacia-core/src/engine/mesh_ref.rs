//! What a [`MeshRef`] holds and the wire form it crosses the C ABI as.

use crate::{Asset, AssetId, MeshRef};

/// The asset type a typed asset reference may turn into a [`MeshRef`]. Only
/// `acacia_mesh::Mesh` implements it; games cannot name it, so they cannot
/// turn another asset's id into a mesh.
pub trait MeshAssetType: Asset {}

/// What a [`MeshRef`] holds, for engine crates that resolve it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MeshRefParts {
    /// No mesh.
    #[default]
    Nil,
    /// An imported mesh asset.
    Asset(AssetId),
    /// The generational handle bits of a `RuntimeMeshRegistry` entry.
    Runtime(u64),
}

// Wire kind tags shared with C# `MeshKind` and `FfiMeshRef`.
const MESH_WIRE_NIL: u8 = 0;
const MESH_WIRE_ASSET: u8 = 1;
const MESH_WIRE_RUNTIME: u8 = 2;

/// Why the wire fields of a mesh reference name no [`MeshRef`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MeshRefWireError {
    #[error("{0} is not a mesh kind")]
    UnknownKind(u8),
    #[error("an empty mesh reference carries no handle or id")]
    EmptyWithPayload,
    #[error("a mesh asset carries no handle")]
    AssetWithHandle,
    #[error("a mesh asset needs a non-nil id")]
    AssetWithoutId,
    #[error("a runtime mesh needs a non-zero generational handle")]
    MissingHandle,
    #[error("a runtime mesh carries no asset id")]
    HandleWithAssetId,
}

/// Split a [`MeshRef`] into what it names.
#[inline]
pub const fn mesh_ref_parts(mesh: MeshRef) -> MeshRefParts {
    mesh.parts()
}

/// Build the [`MeshRef`] that names `parts`.
#[inline]
pub const fn mesh_ref_from_parts(parts: MeshRefParts) -> MeshRef {
    MeshRef::from_parts(parts)
}

/// The wire fields of `mesh`: its kind byte (`0` nil, `1` asset, `2` runtime),
/// its runtime handle bits, and its asset id.
#[inline]
pub const fn mesh_ref_to_wire(mesh: MeshRef) -> (u8, u64, AssetId) {
    match mesh.parts() {
        MeshRefParts::Nil => (MESH_WIRE_NIL, 0, AssetId::NIL),
        MeshRefParts::Asset(id) => (MESH_WIRE_ASSET, 0, id),
        MeshRefParts::Runtime(bits) => (MESH_WIRE_RUNTIME, bits, AssetId::NIL),
    }
}

/// Read the [`MeshRef`] that [`mesh_ref_to_wire`] wrote as `kind`, `handle`,
/// and `asset_id`. The generation is the handle's high half, and no live
/// handle has generation zero.
pub fn mesh_ref_from_wire(kind: u8, handle: u64, asset_id: AssetId) -> Result<MeshRef, MeshRefWireError> {
    let parts = match kind {
        MESH_WIRE_NIL if handle == 0 && asset_id == AssetId::NIL => MeshRefParts::Nil,
        MESH_WIRE_NIL => return Err(MeshRefWireError::EmptyWithPayload),
        MESH_WIRE_ASSET if handle != 0 => return Err(MeshRefWireError::AssetWithHandle),
        MESH_WIRE_ASSET if asset_id == AssetId::NIL => return Err(MeshRefWireError::AssetWithoutId),
        MESH_WIRE_ASSET => MeshRefParts::Asset(asset_id),
        MESH_WIRE_RUNTIME if handle >> 32 == 0 => return Err(MeshRefWireError::MissingHandle),
        MESH_WIRE_RUNTIME if asset_id != AssetId::NIL => return Err(MeshRefWireError::HandleWithAssetId),
        MESH_WIRE_RUNTIME => MeshRefParts::Runtime(handle),
        other => return Err(MeshRefWireError::UnknownKind(other)),
    };
    Ok(MeshRef::from_parts(parts))
}

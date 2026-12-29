//! `MeshRef`: one value for every mesh a script can name.

use acacia_core::{AssetId, AssetRef};
use acacia_mesh::Mesh;

use crate::runtime_mesh::{RuntimeMesh, RuntimeMeshHandle};

/// Which kind of mesh a [`MeshRef`] names.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MeshKind {
    /// An imported mesh asset, named by its asset id.
    Asset,
    /// A runtime mesh a script created and owns.
    Runtime,
}

/// What a [`MeshRef`] holds, for engine crates that resolve it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MeshRefParts {
    /// No mesh.
    #[default]
    Nil,
    /// An imported mesh asset.
    Asset(AssetId),
    /// The generational handle bits of a [`crate::RuntimeMeshRegistry`] entry.
    Runtime(u64),
}

/// A mesh a script uses: an imported mesh asset or a [`RuntimeMesh`].
/// Copy and non-owning: an asset stays resident and a runtime mesh stays alive
/// only while something else holds it.
///
/// It has no `serde` impl, so it never lands in saved data: a saved runtime
/// handle would mean nothing next session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MeshRef {
    parts: MeshRefParts,
}

impl MeshRef {
    /// The reference that names no mesh.
    #[inline]
    pub const fn nil() -> Self {
        Self {
            parts: MeshRefParts::Nil,
        }
    }

    /// Whether this reference names no mesh.
    #[inline]
    pub const fn is_nil(self) -> bool {
        matches!(self.parts, MeshRefParts::Nil)
    }

    /// The kind of mesh named, or `None` for the nil reference.
    #[inline]
    pub const fn kind(self) -> Option<MeshKind> {
        match self.parts {
            MeshRefParts::Nil => None,
            MeshRefParts::Asset(_) => Some(MeshKind::Asset),
            MeshRefParts::Runtime(_) => Some(MeshKind::Runtime),
        }
    }

    #[inline]
    pub(crate) const fn from_parts(parts: MeshRefParts) -> Self {
        Self { parts }
    }

    #[inline]
    pub(crate) const fn parts(self) -> MeshRefParts {
        self.parts
    }
}

impl From<AssetRef<Mesh>> for MeshRef {
    fn from(asset: AssetRef<Mesh>) -> Self {
        if asset.is_nil() {
            Self::nil()
        } else {
            Self::from_parts(MeshRefParts::Asset(asset.id()))
        }
    }
}

impl From<&RuntimeMesh> for MeshRef {
    fn from(mesh: &RuntimeMesh) -> Self {
        Self::from_parts(MeshRefParts::Runtime(mesh.handle().value()))
    }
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
/// and `asset_id`.
pub fn mesh_ref_from_wire(kind: u8, handle: u64, asset_id: AssetId) -> Result<MeshRef, MeshRefWireError> {
    let parts = match kind {
        MESH_WIRE_NIL if handle == 0 && asset_id == AssetId::NIL => MeshRefParts::Nil,
        MESH_WIRE_NIL => return Err(MeshRefWireError::EmptyWithPayload),
        MESH_WIRE_ASSET if handle != 0 => return Err(MeshRefWireError::AssetWithHandle),
        MESH_WIRE_ASSET if asset_id == AssetId::NIL => return Err(MeshRefWireError::AssetWithoutId),
        MESH_WIRE_ASSET => MeshRefParts::Asset(asset_id),
        MESH_WIRE_RUNTIME if RuntimeMeshHandle::from_bits(handle).is_none() => {
            return Err(MeshRefWireError::MissingHandle);
        }
        MESH_WIRE_RUNTIME if asset_id != AssetId::NIL => return Err(MeshRefWireError::HandleWithAssetId),
        MESH_WIRE_RUNTIME => MeshRefParts::Runtime(handle),
        other => return Err(MeshRefWireError::UnknownKind(other)),
    };
    Ok(MeshRef::from_parts(parts))
}

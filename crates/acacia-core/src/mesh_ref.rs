//! `MeshRef`: one value for every mesh a script can name.

use crate::asset_id::AssetRef;
use crate::engine::{MeshAssetType, MeshRefParts};

/// Which kind of mesh a [`MeshRef`] names.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MeshKind {
    /// An imported mesh asset, named by its asset id.
    Asset,
    /// A runtime mesh a script created and owns.
    Runtime,
}

/// A mesh a script uses: an imported mesh asset or a runtime mesh. Copy and
/// non-owning: an asset stays resident and a runtime mesh stays alive only
/// while something else holds it.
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

/// A typed mesh asset reference names that asset; a nil one gives the nil
/// reference. The seal admits only the mesh asset type, so a texture id
/// cannot become a mesh.
impl<T: MeshAssetType> From<AssetRef<T>> for MeshRef {
    fn from(asset: AssetRef<T>) -> Self {
        if asset.is_nil() {
            Self::nil()
        } else {
            Self::from_parts(MeshRefParts::Asset(asset.id()))
        }
    }
}

#[cfg(test)]
#[path = "tests/mesh_ref.rs"]
mod tests;

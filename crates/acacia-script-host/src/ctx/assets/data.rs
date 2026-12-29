//! Data assets, read in the plugin with the rules a managed data class reads
//! the same file with.
//!
//! A data asset is not loaded through a handle: the loader files payload types
//! by a static type id, and a `#[data]` type exists only in the plugin. The
//! host instead hands over the bytes the asset is stored as, through
//! [`AssetSeam::raw_bytes`](super::AssetSeam::raw_bytes), and the plugin
//! decodes them with the type's own value-tree codec.

use alloc::string::ToString;
use alloc::vec::Vec;

use acacia_binary::binary_value::decode_table;
use acacia_core::{Asset, AssetRef};

use super::super::ScriptCtx;
use super::AssetError;
use acacia_tree::{DATA_TYPE_KEY, TreeError, TreeObject};

/// Why a data asset could not be read.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum DataError {
    /// The asset could not be reached, or the catalog files it under another
    /// type than the one asked for.
    #[error("data asset unavailable: {0}")]
    Asset(AssetError),
    /// The stored tree does not read as the type. The path and reason are the
    /// ones a managed data class reports for the same file.
    #[error("{0}")]
    Tree(TreeError),
}

impl From<AssetError> for DataError {
    fn from(error: AssetError) -> Self {
        Self::Asset(error)
    }
}

impl ScriptCtx<'_> {
    /// Read the data asset `asset` names as a new `T`.
    ///
    /// The catalog's type name for the asset must be `T`'s header, the last
    /// `.` segment of its canonical name, or the read fails with
    /// [`AssetError::WrongType`] before any bytes move. The tree reads Strict,
    /// as a managed data class reads it: a key the type does not know is an
    /// error, and a key the file leaves out keeps `T`'s default.
    pub fn load_data<T: Asset + TreeObject>(&self, asset: AssetRef<T>) -> Result<T, DataError> {
        let id = asset.id();
        if super::Assets::get_catalog_type(self, id)? != T::TYPE_NAME {
            return Err(AssetError::WrongType.into());
        }
        let seam = self.asset_seam();
        let mut bytes = Vec::new();
        self.with_world(|world| seam.raw_bytes(world, id, &mut bytes))?;
        read_payload(&bytes).map_err(DataError::Tree)
    }
}

/// A data asset read from the bytes it is stored as: one table whose `type`
/// key names the asset's type and whose other keys are its fields.
pub(in crate::ctx) fn read_payload<T: TreeObject>(bytes: &[u8]) -> Result<T, TreeError> {
    let mut table = decode_table(bytes).map_err(|error| TreeError::new(error.to_string()))?;
    table.remove(DATA_TYPE_KEY);
    acacia_tree::read_data_asset(&table)
}

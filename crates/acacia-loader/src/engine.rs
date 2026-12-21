//! Cross-crate engine helpers for `acacia-loader` types.

use alloc::string::ToString;

use crate::AssetError;

/// Convert a binary codec failure into an [`AssetError::Deserialize`].
pub fn asset_error_from_binary(error: acacia_binary::BinaryError) -> AssetError {
    AssetError::Deserialize(error.to_string())
}

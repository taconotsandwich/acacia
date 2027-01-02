//! Cross-crate engine helpers for `acacia-node` types.

use crate::{NodeAsset, NodeDimension, NodeFile};

/// The node asset a file decodes to.
#[inline]
pub fn node_asset(file: NodeFile) -> NodeAsset {
    NodeAsset(file)
}

/// The file a node asset was decoded from.
#[inline]
pub fn node_asset_file(asset: &NodeAsset) -> &NodeFile {
    &asset.0
}

/// Encode a [`NodeDimension`] to its raw `u8` ABI/wire tag.
#[inline]
pub const fn node_dimension_as_u8(dimension: NodeDimension) -> u8 {
    dimension.as_u8()
}

/// Decode a raw `u8` ABI/wire tag into a [`NodeDimension`].
#[inline]
pub const fn node_dimension_from_u8(value: u8) -> Option<NodeDimension> {
    NodeDimension::from_u8(value)
}

/// Return the lowercase serialized dimension key (`"general"`, `"2d"`, or `"3d"`).
#[inline]
pub const fn node_dimension_as_serialized_key(dimension: NodeDimension) -> &'static str {
    dimension.as_serialized_key()
}

/// Parse a serialized dimension key (`"general"`, `"2d"`, or `"3d"`).
#[inline]
pub fn node_dimension_from_serialized_key(key: &str) -> Option<NodeDimension> {
    NodeDimension::from_serialized_key(key)
}

//! Cross-crate engine helpers for `acacia-collections` types.

use crate::{BvhHandle, SpatialHandle};

/// Reconstruct a [`SpatialHandle`] from its raw `(index, generation)` parts.
#[inline]
pub fn spatial_handle_from_raw_parts(index: u32, generation: u32) -> SpatialHandle {
    SpatialHandle::from_raw_parts(index, generation)
}

/// Decompose a [`SpatialHandle`] into its raw `(index, generation)` parts.
#[inline]
pub fn spatial_handle_into_raw_parts(handle: SpatialHandle) -> (u32, u32) {
    handle.into_raw_parts()
}

/// Reconstruct a [`BvhHandle`] from its raw `(index, generation)` parts.
#[inline]
pub fn bvh_handle_from_raw_parts(index: u32, generation: u32) -> BvhHandle {
    BvhHandle::from_raw_parts(index, generation)
}

/// Decompose a [`BvhHandle`] into its raw `(index, generation)` parts.
#[inline]
pub fn bvh_handle_into_raw_parts(handle: BvhHandle) -> (u32, u32) {
    handle.into_raw_parts()
}

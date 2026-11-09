#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

pub mod aabb;
pub mod bvh_tree;
pub mod handle;
pub mod kd_tree;
pub mod spatial_map;

pub use aabb::{Aabb3D, Frustum, Plane};
pub use bvh_tree::{BvhTree, RayHit};
pub use handle::{BvhHandle, SpatialHandle};
pub use kd_tree::{KdTree, NearestResult};
pub use spatial_map::{SpatialMap, SpatialMapConfig};

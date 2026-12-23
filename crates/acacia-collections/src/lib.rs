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

pub mod bvh_tree;
pub mod handle;
pub mod kd_tree;
pub mod spatial_map;

mod space;

pub use bvh_tree::{BvhTree2D, BvhTree3D, RayHit};
pub use handle::{BvhHandle, SpatialHandle};
pub use kd_tree::{KdTree2D, KdTree3D, NearestResult2D, NearestResult3D};
pub use spatial_map::{SpatialMap2D, SpatialMap3D, SpatialMapConfig2D, SpatialMapConfig3D};

pub mod engine;
pub mod script;

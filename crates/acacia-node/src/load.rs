mod common;
pub mod components;
pub mod format;
pub mod instantiate;
mod node_name;
pub mod remap;
mod tree;
pub mod validation;

pub use crate::file::NODE_FILE_FORMAT;

#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;

#[path = "load/transforms.rs"]
mod transforms;
#[cfg(feature = "dimension-2d")]
pub use transforms::{local_transform_2d_from_data, validate_root_transform_2d_override};
#[cfg(feature = "dimension-3d")]
pub use transforms::{local_transform_from_data, validate_root_transform_override};

#[derive(Debug, Clone, Copy)]
pub enum NodeRootPlacement {
    #[cfg(feature = "dimension-2d")]
    D2(LocalTransform2D),
    #[cfg(feature = "dimension-3d")]
    D3(LocalTransform3D),
}

#[cfg(all(test, feature = "std"))]
#[path = "tests/load/mod.rs"]
mod tests;

#[cfg(all(test, feature = "std", feature = "dimension-3d"))]
#[path = "tests/load/proptest_tests/mod.rs"]
mod proptest_tests;

#[cfg(all(test, feature = "std"))]
#[path = "tests/load/error_variant_tests/mod.rs"]
mod error_variant_tests;
#[cfg(all(test, feature = "std"))]
#[path = "tests/load/strict_instance_tests/mod.rs"]
mod strict_instance_tests;

pub use crate::file::NODE_FILE_FORMAT;

#[path = "load/transforms.rs"]
mod transforms;
#[cfg(feature = "dimension-2d")]
use transforms::local_transform_2d_from_data;
#[cfg(feature = "dimension-3d")]
use transforms::{local_transform_from_data, validate_root_transform_override};

include!("load/format.rs");
include!("load/validation.rs");
include!("load/node_name.rs");
include!("load/components.rs");
include!("load/tree.rs");
include!("load/instantiate.rs");
include!("load/remap.rs");

#[cfg(test)]
#[path = "load/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "load/proptest_tests.rs"]
mod proptest_tests;

#[cfg(test)]
#[path = "load/error_variant_tests.rs"]
mod error_variant_tests;
#[cfg(test)]
#[path = "load/strict_instance_tests.rs"]
mod strict_instance_tests;

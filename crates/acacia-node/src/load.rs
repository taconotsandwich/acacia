pub use crate::file::NODE_FILE_FORMAT_V1;

include!("load/format_v1.rs");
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

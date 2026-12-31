#[cfg(feature = "managed-scripting")]
mod native_scripts;
mod output;
mod places;
mod scripts;
mod watch;
mod writer;

pub use output::{to_toml_string, write_node_file};
pub use watch::{ChangedNodes, NodeWatch};
pub use writer::save_node;
pub(crate) use writer::{RootCountPolicy, save_node_with_root_policy};

#[cfg(test)]
#[path = "tests/save/basic_tests/mod.rs"]
mod basic_tests;
#[cfg(test)]
#[path = "tests/save/output_tests/mod.rs"]
mod output_tests;
#[cfg(test)]
#[path = "tests/save/test_support/mod.rs"]
mod test_support;

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "tests/save/enablement.rs"]
mod enablement_tests;

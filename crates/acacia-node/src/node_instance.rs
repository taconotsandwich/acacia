//! Node asset instance expansion and per-property override merging.

mod expand;
mod normalize;
#[cfg(feature = "scripting")]
mod script_references;
mod types;

pub use expand::*;
pub use normalize::*;
#[cfg(feature = "scripting")]
pub use script_references::*;
pub use types::*;

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/node_instance/dimension_tests/mod.rs"]
mod dimension_tests;
#[cfg(test)]
#[path = "tests/node_instance/expansion_tests/mod.rs"]
mod expansion_tests;
#[cfg(test)]
#[path = "tests/node_instance/scripting_tests/mod.rs"]
mod scripting_tests;
#[cfg(test)]
#[path = "tests/node_instance/test_support/mod.rs"]
mod test_support;

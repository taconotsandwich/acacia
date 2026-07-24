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
#[path = "node_instance/tests/dimensions.rs"]
mod dimension_tests;
#[cfg(test)]
#[path = "node_instance/tests/expansion.rs"]
mod expansion_tests;
#[cfg(test)]
#[path = "node_instance/tests/scripting.rs"]
mod scripting_tests;
#[cfg(test)]
#[path = "node_instance/tests/support.rs"]
mod test_support;

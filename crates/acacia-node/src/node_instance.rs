//! Node asset instance expansion and per-property override merging.

mod expand;
mod normalize;
mod types;

pub use expand::*;
pub use normalize::*;
pub use types::*;

#[cfg(test)]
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

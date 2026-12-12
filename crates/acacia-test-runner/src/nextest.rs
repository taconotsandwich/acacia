//! Discovery and execution of Cargo `#[test]` suites in a project's declared
//! Rust script crates through a pinned `cargo-nextest` executable.

#[cfg(feature = "build")]
pub(crate) mod exec;
mod install;
pub mod protocol;
pub mod tool;

pub use protocol::{
    CargoCaseOutcome, CargoTestCase, NextestRunEvent, build_exact_filter_expression, format_cargo_test_id,
    is_cargo_test_id, parse_cargo_test_id,
};
pub use tool::{NEXTEST_PATH_ENV, NextestToolError, PinnedNextest, managed_binary_path, pinned_version};

#[cfg(all(test, feature = "managed-scripting", feature = "dimension-3d"))]
#[path = "tests/save/native_scripts.rs"]
mod native_script_tests;
#[cfg(feature = "managed-scripting")]
mod native_scripts;
mod output;
mod scripts;
mod writer;

pub use output::*;
pub use writer::*;

#[cfg(test)]
#[path = "tests/save/basic_tests/mod.rs"]
mod basic_tests;
#[cfg(test)]
#[path = "tests/save/output_tests/mod.rs"]
mod output_tests;
#[cfg(all(test, feature = "managed-scripting", feature = "dimension-3d"))]
#[path = "tests/save/script_tests/mod.rs"]
mod script_tests;
#[cfg(test)]
#[path = "tests/save/test_support/mod.rs"]
mod test_support;

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "tests/save/enablement.rs"]
mod enablement_tests;

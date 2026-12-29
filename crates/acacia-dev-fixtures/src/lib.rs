//! Staging the executables and artifacts the verifier steps and tests read.

#![forbid(unsafe_code)]

#[cfg(feature = "benchmarks")]
pub mod bench_games;
pub mod bench_project;
pub mod fixtures;
pub mod import_artifacts;
pub mod test_artifacts;
pub mod wasm_bindgen_cli;

#[cfg(feature = "lighting")]
pub mod bake_lighting;
#[cfg(feature = "build")]
pub mod build;
pub mod check;
pub mod doctor;
pub mod engine_packages;
pub mod error;
pub mod manifest;
#[cfg(feature = "acacia-agent")]
pub mod mcp;
pub mod merge_tool;
pub mod new_project;
pub mod pkg;
#[cfg(feature = "test")]
pub mod project_test;
pub mod routes;
#[cfg(feature = "run")]
pub mod run;
pub mod validate_node;
pub mod watch;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

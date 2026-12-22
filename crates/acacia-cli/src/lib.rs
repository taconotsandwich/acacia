#[cfg(feature = "lighting")]
pub mod bake_lighting;
pub mod check;
pub mod doctor;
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
pub mod validate_node;
pub mod watch;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

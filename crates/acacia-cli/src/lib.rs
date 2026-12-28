#[cfg(feature = "lighting")]
pub mod bake_lighting;
#[cfg(feature = "build")]
pub mod build;
pub mod check;
pub mod doctor;
pub mod engine_packages;
pub mod error;
#[cfg(feature = "import")]
pub mod import;
pub mod manifest;
#[cfg(feature = "acacia-agent")]
pub mod mcp;
pub mod merge_tool;
pub mod new_project;
pub mod pkg;
#[cfg(feature = "test")]
pub mod project_test;
pub mod rename;
pub mod route_commands;
mod router;
pub mod routes;
#[cfg(feature = "run")]
pub mod run;
#[cfg(feature = "editor")]
pub mod scripts;
pub mod validate_node;
pub mod watch;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

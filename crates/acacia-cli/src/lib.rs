pub mod error;
pub mod manifest;
pub mod merge_tool;
pub mod new_project;
pub mod pkg;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

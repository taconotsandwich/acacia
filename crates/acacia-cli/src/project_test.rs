mod args;
pub use args::{BuildArgs, ListArgs, OutputFormat, RunArgs, Selection, TestAction};

#[cfg(test)]
#[path = "tests/project_test/args.rs"]
mod tests;

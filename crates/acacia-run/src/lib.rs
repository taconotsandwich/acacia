#![forbid(unsafe_code)]

pub mod error;
pub mod run;

pub use error::{InstanceExit, RunError};
pub use run::{RunOptions, cmd_run, cmd_run_plan, cmd_run_server};

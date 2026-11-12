#![forbid(unsafe_code)]

pub mod error;
pub mod run;

pub use error::RunError;
pub use run::{cmd_run, cmd_run_server};

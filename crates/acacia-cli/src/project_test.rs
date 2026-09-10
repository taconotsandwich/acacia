use crate::error::CliError;
use acacia_test_runner::TestRunner;
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

mod args;
mod execution;
mod output;
mod reports;
pub use args::{BuildArgs, ListArgs, OutputFormat, RunArgs, Selection, TestAction};

pub fn cmd_test(action: TestAction) -> Result<(), CliError> {
    let timeout = action.build_timeout();
    let runner = Arc::new(
        TestRunner::new()
            .with_build_timeout(timeout)
            .map_err(|failure| CliError::Other(failure.to_string()))?,
    );
    let mut output = io::stdout().lock();
    match action {
        TestAction::Build(args) => {
            let canceled = cancellation_token()?;
            let project = args.project.canonicalize()?;
            let image = acacia_test_runner::project_image(
                &project,
                acacia_test_runner::TestBuildRequest {
                    host: args.host,
                    target: args.target,
                    runtime: args.runtime,
                    timeout,
                },
                &canceled,
            )
            .map_err(|error| CliError::Other(error.to_string()))?;
            output::image(&mut output, &image)?;
            Ok(())
        }
        TestAction::List(args) => {
            execution::list(&runner, cancellation_token()?, args, &mut output)
        }
        TestAction::Run(args) => {
            let cancellation = Arc::new(execution::Cancellation::default());
            let signal_runner = Arc::clone(&runner);
            let signal_cancellation = Arc::clone(&cancellation);
            ctrlc::set_handler(move || {
                if let Some(run_id) = signal_cancellation.interrupt() {
                    signal_runner.cancel(&run_id);
                }
            })
            .map_err(|error| {
                CliError::Other(format!("install test cancellation handler: {error}"))
            })?;
            execution::run(&runner, &cancellation, args, &mut output)
        }
    }
}

fn cancellation_token() -> Result<Arc<AtomicBool>, CliError> {
    let canceled = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&canceled);
    ctrlc::set_handler(move || signal.store(true, Ordering::Release))
        .map_err(|error| CliError::Other(format!("install test cancellation handler: {error}")))?;
    Ok(canceled)
}

#[cfg(test)]
#[path = "tests/project_test/args.rs"]
mod tests;

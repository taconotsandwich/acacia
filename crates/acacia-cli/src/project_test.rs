use crate::error::CliError;
use acacia_test::{FailureKind, TestFailure};
use acacia_test_runner::TestRunner;
use std::{
    io::{self, Read},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

mod args;
mod execution;
mod output;
mod reports;
pub use args::{BuildArgs, ListArgs, OutputFormat, RunArgs, Selection, TestAction};

pub fn cmd_test(action: TestAction) -> Result<(), CliError> {
    let timeout = action.build_timeout();
    let overrides = acacia_test_runner::EnvOverrides::read(|name| std::env::var_os(name));
    let runner = Arc::new(
        TestRunner::new(overrides.clone())
            .with_build_timeout(timeout)
            .map_err(|failure| CliError::Other(failure.to_string()))?,
    );
    let mut output = io::stdout().lock();
    match action {
        TestAction::Build(args) => {
            let canceled = cancellation_token(args.cancel_on_stdin_close)?;
            let result = args
                .project
                .canonicalize()
                .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))
                .and_then(|project| {
                    acacia_test_runner::project_image(
                        &project,
                        acacia_test_runner::TestBuildRequest {
                            host: args.host,
                            target: args.target,
                            runtime: args.runtime,
                            timeout,
                        },
                        &overrides,
                        &canceled,
                    )
                });
            output::build_result(&mut output, &result)?;
            result
                .map(|_| ())
                .map_err(|error| CliError::Other(error.to_string()))
        }
        TestAction::List(args) => {
            execution::list(&runner, cancellation_token(false)?, args, &mut output)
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

fn cancellation_token(cancel_on_stdin_close: bool) -> Result<Arc<AtomicBool>, CliError> {
    let canceled = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&canceled);
    ctrlc::set_handler(move || signal.store(true, Ordering::Release))
        .map_err(|error| CliError::Other(format!("install test cancellation handler: {error}")))?;
    if cancel_on_stdin_close {
        let lifetime = Arc::clone(&canceled);
        // The parent owns the pipe writer for this CLI's lifetime. Do not join
        // this reader on successful exit while that writer is still open.
        std::thread::Builder::new()
            .name("acacia-build-lifetime".into())
            .spawn(move || {
                let mut input = io::stdin().lock();
                let mut bytes = [0; 256];
                loop {
                    match input.read(&mut bytes) {
                        Ok(0) => break,
                        Ok(_) => {}
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
                lifetime.store(true, Ordering::Release);
            })
            .map_err(|error| CliError::Other(format!("watch parent build lifetime: {error}")))?;
    }
    Ok(canceled)
}

#[cfg(test)]
#[path = "tests/project_test/args.rs"]
mod tests;

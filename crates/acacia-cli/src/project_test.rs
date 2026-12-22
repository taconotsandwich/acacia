//! `acacia test`, and the routes `list` and `run` are the short forms of.

use crate::{
    error::CliError,
    routes::{self, RouteCall, RouteReport},
};
use acacia_editor_protocol::routes::api;
use acacia_test::{FailureKind, TestDescriptor, TestFailure};
use acacia_test_runner::TestRunReport;
use std::{
    io::{self, Read},
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

mod args;
mod arguments;
mod execution;
mod output;
mod reports;
pub use args::{BuildArgs, ListArgs, OutputFormat, RunArgs, Selection, TestAction};
pub use arguments::TestArguments;

pub fn cmd_test(action: TestAction) -> Result<(), CliError> {
    match action {
        TestAction::Build(args) => build(args),
        TestAction::List(args) => {
            let reply = routes::run_in_foreground(
                api::PROJECT_TEST_LIST,
                Some(&args.selection.project),
                serde_json::to_value(args.arguments())?,
            )?;
            reply.finish(|value| {
                let tests: Vec<TestDescriptor> = serde_json::from_value(value)?;
                Ok(output::list(&mut io::stdout().lock(), args.format, &tests)?)
            })
        }
        TestAction::Run(args) => {
            let reply = routes::run_in_foreground(
                api::PROJECT_TEST_RUN,
                Some(&args.selection.project),
                serde_json::to_value(args.arguments())?,
            )?;
            reply.finish(|value| {
                let report: TestRunReport = serde_json::from_value(value)?;
                Ok(output::report(&mut io::stdout().lock(), args.format, &report)?)
            })
        }
    }
}

/// The test list route.
pub(crate) fn run_list(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let arguments: TestArguments = serde_json::from_value(call.arguments.clone())?;
    let runner = arguments.runner()?;
    let request = arguments.request(call.required_project()?);
    let (format, mut output) = arguments.output();
    let tests = execution::list(&runner, Arc::clone(&call.cancellation), &request, format, &mut output)?;
    Ok(RouteReport {
        value: serde_json::to_value(tests)?,
        failure: None,
    })
}

/// The test run route. Tests that end cancelled leave their report, and the
/// run fails as cancelled.
pub(crate) fn run_run(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let arguments: TestArguments = serde_json::from_value(call.arguments.clone())?;
    let runner = arguments.runner()?;
    let request = arguments.request(call.required_project()?);
    let (format, mut output) = arguments.output();
    let paths = execution::ReportPaths {
        json: arguments.json_report.as_deref(),
        junit: arguments.junit_report.as_deref(),
        coverage: arguments.coverage_report.as_deref(),
    };
    let report = execution::run(&runner, call, &request, format, &paths, &mut output)?;
    let failure = reports::require_success(&report).err().map(|error| {
        if call.is_cancelled() {
            CliError::Cancelled
        } else {
            error
        }
    });
    Ok(RouteReport {
        value: serde_json::to_value(&report)?,
        failure,
    })
}

/// `acacia test build`, which the editor runs: it builds the project's test image
/// and answers with it, and stops when Ctrl-C or the end of its parent's pipe asks.
fn build(args: BuildArgs) -> Result<(), CliError> {
    let timeout = Duration::from_millis(args.build_timeout_ms);
    let overrides = acacia_test_runner::EnvOverrides::read(|name| std::env::var_os(name));
    let canceled = routes::interruption()?;
    if args.cancel_on_stdin_close {
        watch_parent(Arc::clone(&canceled))?;
    }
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
    output::build_result(&mut io::stdout().lock(), &result)?;
    result.map(|_| ()).map_err(CliError::from)
}

fn watch_parent(canceled: Arc<std::sync::atomic::AtomicBool>) -> Result<(), CliError> {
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
            canceled.store(true, Ordering::Release);
        })
        .map(|_| ())
        .map_err(|source| CliError::ParentLifetimeWatchSpawn { source })
}

#[cfg(test)]
#[path = "tests/project_test/args.rs"]
mod tests;

use super::{
    OutputFormat, output,
    reports::{prepare_report_path, report_failure, write_reports},
};
use crate::{error::CliError, routes::RouteCall};
use acacia_test::{FailureKind, TestDescriptor, TestEvent, TestFailure};
use acacia_test_runner::{TestRunReport, TestRunRequest, TestRunner};
use std::{
    io::Write,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How often a run looks for the call's cancellation.
const CANCELLATION_POLL: Duration = Duration::from_millis(25);

/// Sets a flag when dropped, so that a panic still lets a polling thread end.
struct SetOnDrop<'a>(&'a AtomicBool);

impl Drop for SetOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// The files a run saves its results to.
pub(super) struct ReportPaths<'a> {
    pub json: Option<&'a Path>,
    pub junit: Option<&'a Path>,
    pub coverage: Option<&'a Path>,
}

pub(super) fn list(
    runner: &TestRunner,
    canceled: Arc<AtomicBool>,
    request: &TestRunRequest,
    format: OutputFormat,
    output: &mut impl Write,
) -> Result<Vec<TestDescriptor>, CliError> {
    let tests = runner
        .discover_suite(&request.project, request.suite, canceled)
        .map_err(|failure| report_failure(output, format, failure))?;
    select_tests(request, tests).map_err(|failure| report_failure(output, format, failure))
}

/// Run the selected tests, streaming their events to `output` as they happen,
/// until they end or `call` is cancelled.
pub(super) fn run(
    runner: &TestRunner,
    call: &RouteCall,
    request: &TestRunRequest,
    format: OutputFormat,
    paths: &ReportPaths,
    output: &mut impl Write,
) -> Result<TestRunReport, CliError> {
    let mut output_error = None;
    let mut failure_emitted = false;
    let mut run_id = None;
    let finished = AtomicBool::new(false);
    let outcome = std::thread::scope(|scope| {
        let _end_polling = SetOnDrop(&finished);
        scope.spawn(|| {
            while !finished.load(Ordering::Acquire) {
                if call.is_cancelled() {
                    runner.cancel_all();
                }
                std::thread::sleep(CANCELLATION_POLL);
            }
        });
        runner.run(request, |event| {
            if let TestEvent::RunStarted { run_id: started } = &event {
                if call.is_cancelled() {
                    runner.cancel(started);
                }
                run_id = Some(started.clone());
            }
            failure_emitted |= matches!(event, TestEvent::RunFailed { .. });
            if output_error.is_none()
                && let Err(error) = output::event(output, format, &event)
            {
                output_error = Some(error);
                if let Some(run_id) = &run_id {
                    runner.cancel(run_id);
                }
            }
        })
    });
    if let Some(error) = output_error {
        return Err(error.into());
    }
    let report = outcome.map_err(|failure| {
        if failure_emitted && format != OutputFormat::Json {
            CliError::from(failure)
        } else {
            report_failure(output, format, failure)
        }
    })?;
    if let Some(path) = paths.coverage {
        let coverage = report
            .contract_coverage
            .as_ref()
            .ok_or(CliError::MissingContractCoverageReport)?;
        prepare_report_path(path)?;
        acacia_test_runner::write_coverage_json(coverage, path)?;
    }
    write_reports(&report, paths.json, paths.junit)?;
    Ok(report)
}

fn select_tests(request: &TestRunRequest, tests: Vec<TestDescriptor>) -> Result<Vec<TestDescriptor>, TestFailure> {
    let tests = tests
        .into_iter()
        .filter(|test| request.matches(test))
        .collect::<Vec<_>>();
    for id in &request.ids {
        if !tests.iter().any(|test| test.id == *id) {
            return Err(TestFailure::new(
                FailureKind::Setup,
                format!("selected test was not discovered: {id}"),
            ));
        }
    }
    Ok(tests)
}

#[cfg(test)]
#[path = "../tests/project_test/execution.rs"]
mod tests;

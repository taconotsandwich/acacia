use super::{
    ListArgs, OutputFormat, RunArgs, output,
    reports::{finish_report, prepare_report_path, report_failure},
};
use crate::error::CliError;
use acacia_test::{FailureKind, TestDescriptor, TestEvent, TestFailure};
use acacia_test_runner::{TestRunRequest, TestRunner};
use std::{
    io::Write,
    sync::{Arc, Mutex, atomic::AtomicBool},
};

pub(super) fn list(
    runner: &TestRunner,
    canceled: Arc<AtomicBool>,
    args: ListArgs,
    output: &mut impl Write,
) -> Result<(), CliError> {
    let request = args.selection.into_request();
    let tests = runner
        .discover(&request.project, canceled)
        .map_err(|failure| report_failure(output, args.format, failure))?;
    let tests = select_tests(&request, tests)
        .map_err(|failure| report_failure(output, args.format, failure))?;
    output::list(output, args.format, &tests)?;
    Ok(())
}

pub(super) fn run(
    runner: &TestRunner,
    cancellation: &Cancellation,
    args: RunArgs,
    output: &mut impl Write,
) -> Result<(), CliError> {
    let mut request = args.selection.into_request();
    request.host = args.host;
    request.target = args.target;
    request.runtime = args.runtime;
    request.device = args.device;
    request.grant_microphone = args.grant_microphone;
    request.presentation = args.presentation;
    request.gpu_adapter = args.gpu_adapter;
    request.artifact_root = args.artifact_root;
    request.contracts = args.contracts;
    request.update_baselines = args.update_baselines;
    let mut output_error = None;
    let mut failure_emitted = false;
    let outcome = runner.run(&request, |event| {
        if let TestEvent::RunStarted { run_id } = &event
            && cancellation.started(run_id)
        {
            runner.cancel(run_id);
        }
        failure_emitted |= matches!(event, TestEvent::RunFailed { .. });
        if output_error.is_none()
            && let Err(error) = output::event(output, args.format, &event)
        {
            output_error = Some(error);
            if let Some(run_id) = cancellation.interrupt() {
                runner.cancel(&run_id);
            }
        }
    });
    cancellation.finished();
    if let Some(error) = output_error {
        return Err(error.into());
    }
    let report = outcome.map_err(|failure| {
        if failure_emitted && args.format != OutputFormat::Json {
            CliError::Other(failure.to_string())
        } else {
            report_failure(output, args.format, failure)
        }
    })?;
    if let Some(path) = &args.coverage_report {
        let coverage = report.contract_coverage.as_ref().ok_or_else(|| {
            CliError::Other("runner omitted the requested contract coverage report".to_owned())
        })?;
        prepare_report_path(path)?;
        acacia_test_runner::write_coverage_json(coverage, path)?;
    }
    finish_report(
        output,
        args.format,
        &report,
        args.json_report.as_deref(),
        args.junit_report.as_deref(),
    )
}

fn select_tests(
    request: &TestRunRequest,
    tests: Vec<TestDescriptor>,
) -> Result<Vec<TestDescriptor>, TestFailure> {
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

#[derive(Default)]
pub(super) struct Cancellation(Mutex<CancellationState>);

#[derive(Default)]
struct CancellationState {
    run_id: Option<String>,
    interrupted: bool,
}

impl Cancellation {
    pub(super) fn interrupt(&self) -> Option<String> {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.interrupted = true;
        state.run_id.clone()
    }

    pub(super) fn started(&self, run_id: &str) -> bool {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.run_id = Some(run_id.to_owned());
        state.interrupted
    }

    pub(super) fn finished(&self) {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .run_id = None;
    }
}

#[cfg(test)]
#[path = "../tests/project_test/execution.rs"]
mod tests;

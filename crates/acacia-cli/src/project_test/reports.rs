use super::{OutputFormat, output};
use crate::error::CliError;
use acacia_test::TestFailure;
use acacia_test_runner::TestRunReport;
use std::{
    io::{self, Write},
    path::Path,
};

pub(super) fn finish_report(
    output: &mut impl Write,
    format: OutputFormat,
    report: &TestRunReport,
    json_report: Option<&Path>,
    junit_report: Option<&Path>,
) -> Result<(), CliError> {
    if let Some(path) = json_report {
        prepare_report_path(path)?;
        acacia_test_runner::write_json(report, path)?;
    }
    if let Some(path) = junit_report {
        prepare_report_path(path)?;
        acacia_test_runner::write_junit(report, path)?;
    }
    output::report(output, format, report)?;
    require_success(report)
}

pub(super) fn prepare_report_path(path: &Path) -> Result<(), io::Error> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

pub(super) fn report_failure(output: &mut impl Write, format: OutputFormat, failure: TestFailure) -> CliError {
    match output::failure(output, format, &failure) {
        Ok(()) => CliError::from(failure),
        Err(error) => error.into(),
    }
}

pub(super) fn require_success(report: &TestRunReport) -> Result<(), CliError> {
    if let Some(coverage) = &report.contract_coverage {
        coverage.require_coverage()?;
    }
    if report.passed() {
        Ok(())
    } else {
        Err(CliError::ProjectTestsFailed {
            passed: report.results.iter().filter(|result| result.passed()).count(),
            total: report.results.len(),
            run_id: report.run_id.clone(),
        })
    }
}

#[cfg(test)]
#[path = "../tests/project_test/output.rs"]
mod tests;

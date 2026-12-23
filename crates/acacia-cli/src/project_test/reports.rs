use super::{OutputFormat, output};
use crate::error::CliError;
use acacia_test::TestFailure;
use acacia_test_runner::TestRunReport;
use std::io::Write;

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

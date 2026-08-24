use std::{io::Write, path::Path, time::Duration};

use super::{
    options::VerifyOptions,
    report::{format_step_report, format_summary, StepOutcome, StepReport, VerifySummary},
};

pub(crate) fn report_initialization_failure(
    output: &mut dyn Write,
    options: &VerifyOptions,
    log_dir: &Path,
    id: &str,
    name: &str,
    reason: String,
) -> Result<(), String> {
    let report = StepReport {
        id: id.to_string(),
        name: name.to_string(),
        command: vec!["internal verifier initialization".to_string()],
        evidence_policy: "verifier-initialization".to_string(),
        optional_capability: false,
        evidence: None,
        duration: Duration::ZERO,
        outcome: StepOutcome::Failed(reason),
        stdout_log: None,
        stderr_log: None,
    };
    let summary = VerifySummary {
        tier: options.tier,
        mode: options.mode,
        duration: Duration::ZERO,
        log_dir: log_dir.to_path_buf(),
        reports: vec![report],
    };
    if options.json {
        writeln!(output, "{}", summary.to_json())
            .map_err(|error| format!("write verifier JSON failure: {error}"))?;
    } else {
        write!(output, "{}", format_step_report(&summary.reports[0], 1, 1))
            .map_err(|error| format!("write verifier failure: {error}"))?;
        writeln!(output)
            .and_then(|()| write!(output, "{}", format_summary(&summary)))
            .map_err(|error| format!("write verifier failure summary: {error}"))?;
    }
    Err(summary.failure_message())
}

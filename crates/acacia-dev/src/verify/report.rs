use std::{path::PathBuf, time::Duration};

use serde_json::{json, Value};

use super::options::VerifyTier;

pub(crate) struct VerifySummary {
    pub(crate) tier: VerifyTier,
    pub(crate) duration: Duration,
    pub(crate) log_dir: PathBuf,
    pub(crate) reports: Vec<StepReport>,
}

impl VerifySummary {
    pub(crate) fn passed(&self) -> bool {
        self.reports
            .iter()
            .all(|report| !report.outcome.blocks_success(self.tier))
    }

    pub(super) fn failure_message(&self) -> String {
        let failures = self
            .reports
            .iter()
            .filter(|report| report.outcome.blocks_success(self.tier))
            .map(|report| format!("{} {}", report.name, report.outcome.label()))
            .collect::<Vec<_>>();
        format!(
            "verify-{} failed after {:.1?}: {}",
            self.tier.name(),
            self.duration,
            failures.join(", ")
        )
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "tier": self.tier.name(),
            "passed": self.passed(),
            "durationMs": self.duration.as_millis(),
            "logDir": self.log_dir.display().to_string(),
            "steps": self.reports.iter().map(StepReport::to_json).collect::<Vec<_>>(),
        })
    }
}

pub(super) fn print_step_report(report: &StepReport) {
    match &report.outcome {
        StepOutcome::Passed => println!("passed in {:.1?}", report.duration),
        StepOutcome::Unavailable(message) => println!("unavailable: {message}"),
        StepOutcome::Failed(reason) => println!("failed: {reason}"),
        StepOutcome::TimedOut(timeout) => println!("timeout after {}s", timeout.as_secs()),
    }
    if let Some(path) = &report.stdout_log {
        println!("stdout log: {}", path.display());
    }
    if let Some(path) = &report.stderr_log {
        println!("stderr log: {}", path.display());
    }
}

pub(super) fn print_summary(summary: &VerifySummary) {
    println!();
    println!("logs: {}", summary.log_dir.display());
    println!("summary:");
    for report in &summary.reports {
        println!(
            "  - {}: {} ({:.1?})",
            report.name,
            report.outcome.label(),
            report.duration
        );
    }
    if summary.passed() {
        println!(
            "verify-{} passed in {:.1?}",
            summary.tier.name(),
            summary.duration
        );
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StepReport {
    pub(crate) name: String,
    pub(crate) command: Vec<String>,
    pub(crate) duration: Duration,
    pub(crate) outcome: StepOutcome,
    pub(crate) stdout_log: Option<PathBuf>,
    pub(crate) stderr_log: Option<PathBuf>,
}

impl StepReport {
    fn to_json(&self) -> Value {
        json!({
            "name": &self.name,
            "command": &self.command,
            "status": self.outcome.label(),
            "detail": self.outcome.detail(),
            "durationMs": self.duration.as_millis(),
            "stdoutLog": self.stdout_log.as_ref().map(|path| path.display().to_string()),
            "stderrLog": self.stderr_log.as_ref().map(|path| path.display().to_string()),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StepOutcome {
    Passed,
    Failed(String),
    TimedOut(Duration),
    Unavailable(String),
}

impl StepOutcome {
    fn label(&self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed(_) => "failed",
            Self::TimedOut(_) => "timed-out",
            Self::Unavailable(_) => "unavailable",
        }
    }

    fn detail(&self) -> Option<String> {
        match self {
            Self::Passed => None,
            Self::Failed(reason) | Self::Unavailable(reason) => Some(reason.clone()),
            Self::TimedOut(timeout) => Some(format!("timeout after {}s", timeout.as_secs())),
        }
    }

    pub(super) fn blocks_success(&self, tier: VerifyTier) -> bool {
        match self {
            Self::Passed => false,
            Self::Unavailable(_) if tier.allows_unavailable() => false,
            Self::Unavailable(_) | Self::Failed(_) | Self::TimedOut(_) => true,
        }
    }
}

use std::{fmt::Write, path::PathBuf, time::Duration};

use serde_json::{json, Value};

use super::options::{VerifyMode, VerifyTier};
use crate::cargo_target::current_host_triple;

pub(crate) struct VerifySummary {
    pub(crate) tier: VerifyTier,
    pub(crate) mode: VerifyMode,
    pub(crate) duration: Duration,
    pub(crate) log_dir: PathBuf,
    pub(crate) reports: Vec<StepReport>,
}

impl VerifySummary {
    pub(crate) fn passed(&self) -> bool {
        self.reports
            .iter()
            .all(|report| !report.blocks_success(self.tier))
    }

    fn cached_count(&self) -> usize {
        self.reports
            .iter()
            .filter(|report| report.outcome == StepOutcome::Cached)
            .count()
    }

    fn executed_pass_count(&self) -> usize {
        self.reports
            .iter()
            .filter(|report| report.outcome == StepOutcome::Passed)
            .count()
    }

    fn unavailable_reports(&self) -> impl Iterator<Item = &StepReport> {
        self.reports
            .iter()
            .filter(|report| matches!(report.outcome, StepOutcome::Unavailable(_)))
    }

    fn unavailable_count(&self) -> usize {
        self.unavailable_reports().count()
    }

    pub(super) fn failure_message(&self) -> String {
        let failures = self
            .reports
            .iter()
            .filter(|report| report.blocks_success(self.tier))
            .map(|report| format!("{} {}", report.name, report.outcome.label()))
            .collect::<Vec<_>>();
        format!(
            "{} {} failed after {:.1?}: {}",
            self.mode.name(),
            self.tier.name(),
            self.duration,
            failures.join(", ")
        )
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({
            "tier": self.tier.name(),
            "mode": self.mode.name(),
            "host": current_host_triple(),
            "passed": self.passed(),
            "durationMs": self.duration.as_millis(),
            "logDir": self.log_dir.display().to_string(),
            "executedPassedSteps": self.executed_pass_count(),
            "cachedSteps": self.cached_count(),
            "unavailableSteps": self.unavailable_count(),
            "unavailableStepIds": self
                .unavailable_reports()
                .map(|report| report.id.as_str())
                .collect::<Vec<_>>(),
            "steps": self.reports.iter().map(StepReport::to_json).collect::<Vec<_>>(),
        })
    }
}

pub(crate) fn format_step_report(report: &StepReport, index: usize, total: usize) -> String {
    let mut output = String::new();
    match &report.outcome {
        StepOutcome::Passed => {
            let _ = writeln!(
                output,
                "[{index}/{total}] passed {} ({:.1?})",
                report.name, report.duration
            );
        }
        StepOutcome::Cached => {
            let _ = writeln!(output, "[{index}/{total}] cached {}", report.name);
        }
        StepOutcome::Unavailable(message) => {
            let _ = writeln!(
                output,
                "[{index}/{total}] unavailable (not run) {} ({:.1?}): {message}",
                report.name, report.duration
            );
        }
        StepOutcome::Failed(reason) => {
            let _ = writeln!(
                output,
                "[{index}/{total}] failed {} ({:.1?}): {reason}",
                report.name, report.duration
            );
        }
        StepOutcome::Unreadable(reason) => {
            let _ = writeln!(
                output,
                "[{index}/{total}] unreadable {} ({:.1?}): {reason}",
                report.name, report.duration
            );
        }
        StepOutcome::TimedOut(timeout) => {
            let _ = writeln!(
                output,
                "[{index}/{total}] timed out {} ({:.1?}; limit {}s)",
                report.name,
                report.duration,
                timeout.as_secs()
            );
        }
    }

    if matches!(
        &report.outcome,
        StepOutcome::Failed(_) | StepOutcome::Unreadable(_) | StepOutcome::TimedOut(_)
    ) {
        if let Some(path) = &report.stdout_log {
            let _ = writeln!(output, "  stdout: {}", path.display());
        }
        if let Some(path) = &report.stderr_log {
            let _ = writeln!(output, "  stderr: {}", path.display());
        }
    }
    output
}

pub(crate) fn format_summary(summary: &VerifySummary) -> String {
    let mut output = String::new();
    let unavailable = summary.unavailable_count();
    if summary.passed() {
        if unavailable == 0 {
            let _ = writeln!(
                output,
                "{} {} passed in {:.1?}",
                summary.mode.name(),
                summary.tier.name(),
                summary.duration
            );
        } else {
            let unavailable_noun = if unavailable == 1 { "step" } else { "steps" };
            let _ = writeln!(
                output,
                "{} {} completed with {unavailable} unavailable {unavailable_noun} not run in \
                 {:.1?}",
                summary.mode.name(),
                summary.tier.name(),
                summary.duration
            );
        }
    }
    let noun = if summary.reports.len() == 1 {
        "step"
    } else {
        "steps"
    };
    let cached = summary.cached_count();
    let mut split = format!(
        "{} of {} {noun} executed and passed, {cached} cached",
        summary.executed_pass_count(),
        summary.reports.len()
    );
    if unavailable > 0 {
        let _ = write!(split, ", {unavailable} unavailable");
    }
    let _ = writeln!(output, "{split}");
    if unavailable > 0 {
        let _ = writeln!(output, "unavailable steps not run:");
        for report in summary.unavailable_reports() {
            let StepOutcome::Unavailable(reason) = &report.outcome else {
                unreachable!("unavailable report iterator returned another outcome");
            };
            let _ = writeln!(output, "  {}: {reason}", report.id);
        }
    }
    if cached > 0 {
        let _ = writeln!(
            output,
            "{cached} of {} {noun} cached (matching step, policy, inputs, and artifacts from their last pass; evidence not re-evaluated); use --all to re-run everything",
            summary.reports.len()
        );
    }
    let _ = writeln!(output, "logs: {}", summary.log_dir.display());
    output
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StepReport {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) command: Vec<String>,
    pub(crate) evidence_policy: String,
    pub(crate) optional_capability: bool,
    pub(crate) evidence: Option<String>,
    pub(crate) duration: Duration,
    pub(crate) outcome: StepOutcome,
    pub(crate) stdout_log: Option<PathBuf>,
    pub(crate) stderr_log: Option<PathBuf>,
}

impl StepReport {
    pub(crate) fn blocks_success(&self, tier: VerifyTier) -> bool {
        if self.optional_capability && matches!(self.outcome, StepOutcome::Unavailable(_)) {
            return false;
        }
        self.outcome.blocks_success(tier)
    }

    fn to_json(&self) -> Value {
        json!({
            "id": &self.id,
            "name": &self.name,
            "command": &self.command,
            "evidencePolicy": &self.evidence_policy,
            "optionalCapability": self.optional_capability,
            "evidence": &self.evidence,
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
    Cached,
    Failed(String),
    Unreadable(String),
    TimedOut(Duration),
    Unavailable(String),
}

impl StepOutcome {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Cached => "cached",
            Self::Failed(_) => "failed",
            Self::Unreadable(_) => "unreadable",
            Self::TimedOut(_) => "timed-out",
            Self::Unavailable(_) => "unavailable",
        }
    }

    fn detail(&self) -> Option<String> {
        match self {
            Self::Passed | Self::Cached => None,
            Self::Failed(reason) | Self::Unreadable(reason) | Self::Unavailable(reason) => {
                Some(reason.clone())
            }
            Self::TimedOut(timeout) => Some(format!("timeout after {}s", timeout.as_secs())),
        }
    }

    pub(super) fn blocks_success(&self, tier: VerifyTier) -> bool {
        match self {
            Self::Passed | Self::Cached => false,
            Self::Unavailable(_) if tier.tolerates_unavailable_requirements() => false,
            Self::Unavailable(_) | Self::Failed(_) | Self::Unreadable(_) | Self::TimedOut(_) => {
                true
            }
        }
    }
}

use std::time::Duration;

use super::super::{
    report::{StepOutcome, StepReport},
    step::Step,
};

pub(super) fn step_source_stability_report(step: &Step, reason: String) -> StepReport {
    StepReport {
        id: step.id.as_str().to_string(),
        name: step.name.to_string(),
        command: step.command_words(),
        evidence_policy: step.evidence_policy.descriptor(),
        optional_capability: step.requires_target_device(),
        evidence: None,
        duration: Duration::ZERO,
        outcome: StepOutcome::Failed(reason),
        stdout_log: None,
        stderr_log: None,
    }
}

pub(super) fn source_stability_report(reason: String) -> StepReport {
    StepReport {
        id: "verify.source-stability".to_string(),
        name: "whole-tree source stability".to_string(),
        command: vec!["internal source-stability check".to_string()],
        evidence_policy: "source-stability".to_string(),
        optional_capability: false,
        evidence: None,
        duration: Duration::ZERO,
        outcome: StepOutcome::Failed(reason),
        stdout_log: None,
        stderr_log: None,
    }
}

pub(super) fn cached_report(step: &Step) -> StepReport {
    StepReport {
        id: step.id.as_str().to_string(),
        name: step.name.to_string(),
        command: step.command_words(),
        evidence_policy: step.evidence_policy.descriptor(),
        optional_capability: step.requires_target_device(),
        // Cache entries bind the step identity and policy, but do not preserve
        // captured output. Do not present a cache hit as freshly parsed evidence.
        evidence: None,
        duration: Duration::ZERO,
        outcome: StepOutcome::Cached,
        stdout_log: None,
        stderr_log: None,
    }
}

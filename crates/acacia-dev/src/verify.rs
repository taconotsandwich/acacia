mod artifact;
mod cache;
mod evidence;
mod inputs;
mod options;
mod prewarm;
mod process;
mod report;
mod runner;
mod step;

#[path = "verify_steps.rs"]
mod verify_steps;

#[allow(unused_imports)]
pub(super) use self::{
    artifact::ArtifactKind,
    evidence::{CargoTestTarget, EvidencePolicy, StepId},
    options::{filter_steps, verify_plan_json, VerifyOptions, VerifyTier},
    report::{StepOutcome, StepReport, VerifySummary},
    runner::{check, plan, tiers},
    step::{HostPlatform, Step, StepKind, StepRunConfig, UiPlatform},
    verify_steps::*,
};

#[cfg(test)]
pub(super) use self::{
    cache::{
        inherited_environment_identity_from, qualification_implementation_identity,
        tool_identity_with, FingerprintMemo, StepCache, StepCacheEntry,
    },
    inputs::{cargo_scoped_packages, step_pathspecs, STEP_EXTRA_INPUTS},
    prewarm::{prewarm_commands, PrewarmCommand},
    process::{run_captured_command, spawn_isolated_process},
    report::{format_step_report, format_summary},
    runner::{
        format_check_help, format_plan_help, format_plan_if_requested, format_tier_catalog,
        reusable_step_names, run_or_reuse_step,
    },
};

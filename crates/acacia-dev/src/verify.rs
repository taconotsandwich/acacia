mod artifact;
mod cache;
mod capability;
mod evidence;
mod identity;
mod initialization;
mod inputs;
mod options;
mod prewarm;
mod report;
mod run_lock;
mod runner;
mod schedule;
mod step;
mod step_support;

#[path = "verify_steps.rs"]
mod verify_steps;

#[allow(unused_imports)]
pub(super) use self::{
    capability::RequiredCapabilityKind,
    evidence::{
        AcceptancePartition, DotnetTestCommand, DotnetTrxArtifact, EvidencePolicy,
        HostExpectations, LibtestRunner, LibtestSelection, LibtestSuite, LibtestTarget, StepId,
    },
    options::{filter_steps, verify_plan_json, VerifyOptions, VerifyTier},
    report::{StepOutcome, StepReport, VerifySummary},
    runner::{check, plan, tiers},
    schedule::{step_placements, StepPlacement},
    step::{HostPlatform, Step, StepKind, StepResource, StepRunConfig, UiPlatform},
    verify_steps::*,
};

#[cfg(test)]
pub(super) use self::evidence::{cargo_command, no_op_mode_error};
#[cfg(test)]
pub(super) use self::{
    artifact::{read_output_artifact, RetainedFile, WorkspaceArtifact},
    cache::{
        environment_file_identity_from, inherited_environment_identity_from,
        qualification_implementation_identity, tool_identity_with, FingerprintMemo, StepCache,
        StepCacheEntry,
    },
    identity::{compiled_verifier_sources, identity_for_test, verifier_source_identity_error},
    inputs::step_pathspecs,
    options::VerifyMode,
    prewarm::{prewarm_commands, PrewarmCommand},
    report::{format_step_report, format_summary},
    runner::{
        format_check_help, format_plan_help, format_plan_if_requested, format_tier_catalog,
        reusable_step_ids, run_or_reuse_step, run_or_reuse_step_with_source_identity,
        run_with_root_output, should_stop_after_step, step_cache_salt, step_fingerprint,
    },
};

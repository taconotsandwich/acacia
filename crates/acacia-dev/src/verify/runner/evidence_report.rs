//! `evidence [tier]` — which test targets have recorded names, and on which host.
//!
//! A gate can only compare a run against names somebody recorded, and the host
//! that could record a suite is often not the host that runs the tier holding
//! it. That gap is invisible from inside a run: the tier that tolerates
//! unavailable steps passes over them, and the tier that enforces them never
//! executes anywhere else. This command runs nothing and reads only checked-in
//! data, so "what has never been recorded, anywhere" has one answer no matter
//! which machine asks it.

use std::fmt::Write as _;

use crate::{verify::verify_steps::inventories, workspace_root};

use super::super::{
    evidence::{modeled_hosts, DotnetTestTarget, LibtestTarget},
    identity::verifier_source_identity_error,
    options::VerifyTier,
    step::{HostPlatform, Step, StepKind, UiPlatform},
};

/// One recordable test target, on one host the step that owns it can run on.
///
/// `names` is `None` when nothing was ever recorded, which is the finding this
/// report exists for. It is `Some(0)` for a target recorded running no tests,
/// which is a measurement like any other.
#[derive(Debug)]
pub(crate) struct EvidenceRow {
    step_id: String,
    host_requirement: &'static str,
    target: String,
    host: &'static str,
    names: Option<usize>,
}

pub(crate) fn evidence(args: Vec<String>) -> Result<(), String> {
    let tier = match args.as_slice() {
        [] => VerifyTier::AllAvailable,
        [tier] => VerifyTier::parse(tier)?,
        _ => return Err("evidence accepts at most one tier".to_string()),
    };
    let root = workspace_root()?;
    if let Some(reason) = verifier_source_identity_error(&root) {
        return Err(reason);
    }
    let rows = tier_rows(&tier.steps())?;
    print!("{}", format_rows(tier, &rows));
    unrecorded_error(tier, &rows).map_or(Ok(()), Err)
}

/// Every recordable target in the tier, in catalog order.
pub(crate) fn tier_rows(steps: &[Step]) -> Result<Vec<EvidenceRow>, String> {
    let mut rows = Vec::new();
    for step in steps {
        if let Some(target) = step.evidence_policy.libtest_target() {
            rows.extend(libtest_rows(step, target));
        } else if let Some(target) = step.evidence_policy.dotnet_test_target() {
            rows.extend(dotnet_rows(step, target)?);
        }
    }
    Ok(rows)
}

/// A libtest suite already carries its recorded names per host, narrowed to the
/// hosts its step runs on, so the rows are a read of what the gate itself will
/// compare against.
fn libtest_rows(step: &Step, target: &LibtestTarget) -> Vec<EvidenceRow> {
    target
        .required_suites
        .iter()
        .flat_map(|suite| {
            let descriptor = suite.descriptor();
            suite
                .expectations
                .values()
                .into_iter()
                .filter_map(move |(host, outcome)| {
                    outcome.map(|outcome| EvidenceRow {
                        step_id: step.id.as_str().to_owned(),
                        host_requirement: host_requirement(&step.kind),
                        target: descriptor.clone(),
                        host,
                        names: outcome.passed_inventory.as_ref().map(Vec::len),
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The dotnet contract carries one inventory, the running host's, because that
/// is the only one its gate compares against. Answering for a host this machine
/// is not therefore means reading the recorded files directly.
fn dotnet_rows(step: &Step, target: &DotnetTestTarget) -> Result<Vec<EvidenceRow>, String> {
    let step_id = step.id.as_str();
    let package = target.command.project_name().ok_or_else(|| {
        format!(
            "{step_id} declares project `{}` without a csproj project name",
            target.command.project
        )
    })?;
    let target_key = inventories::DOTNET_TARGET_KEY;
    Ok(modeled_hosts(step.kind.modeled_host_scope())
        .into_iter()
        .map(|host| EvidenceRow {
            step_id: step_id.to_owned(),
            host_requirement: host_requirement(&step.kind),
            target: format!("{package}:{target_key}"),
            host,
            names: inventories::names_for(step_id, package, target_key, host).map(<[String]>::len),
        })
        .collect())
}

fn host_requirement(kind: &StepKind) -> &'static str {
    match kind {
        StepKind::Command => "any host",
        StepKind::HostRequired(HostPlatform::LinuxX86_64) => "linux x86_64",
        StepKind::HostRequired(HostPlatform::MacOsAarch64) => "macos aarch64",
        StepKind::HostRequired(HostPlatform::UnixDesktop) => "unix desktop",
        StepKind::UiSessionRequired(UiPlatform::LinuxKde) => "linux ui session",
        StepKind::UiSessionRequired(UiPlatform::MacOs) => "macos ui session",
    }
}

pub(crate) fn format_rows(tier: VerifyTier, rows: &[EvidenceRow]) -> String {
    let unrecorded = rows.iter().filter(|row| row.names.is_none()).count();
    let mut output = format!(
        "{}: {} target{} across the hosts they run on, {unrecorded} with no recorded test names\n",
        tier.name(),
        rows.len(),
        if rows.len() == 1 { "" } else { "s" }
    );
    let target_width = rows.iter().map(|row| row.target.len()).max().unwrap_or(0);
    let host_width = rows.iter().map(|row| row.host.len()).max().unwrap_or(0);
    let mut heading = None;
    for row in rows {
        let step = (row.step_id.as_str(), row.host_requirement);
        if heading != Some(step) {
            let _ = write!(output, "\n{} ({})\n", step.0, step.1);
            heading = Some(step);
        }
        let names = match row.names {
            Some(count) => count.to_string(),
            None => "not recorded".to_string(),
        };
        let _ = writeln!(
            output,
            "  {:target_width$}  {:host_width$}  {names}",
            row.target, row.host
        );
    }
    output
}

/// Named separately from the table so the exit status says what is wrong even
/// when the table itself has scrolled away.
pub(crate) fn unrecorded_error(tier: VerifyTier, rows: &[EvidenceRow]) -> Option<String> {
    const SHOWN: usize = 5;
    let unrecorded = rows
        .iter()
        .filter(|row| row.names.is_none())
        .map(|row| format!("{} {} on {}", row.step_id, row.target, row.host))
        .collect::<Vec<_>>();
    if unrecorded.is_empty() {
        return None;
    }
    let mut listed = unrecorded
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if let Some(remaining) = unrecorded.len().checked_sub(SHOWN).filter(|rest| *rest > 0) {
        let _ = write!(listed, ", and {remaining} more marked `not recorded` above");
    }
    Some(format!(
        "{} target{} in tier `{}` ha{} no recorded test names: {listed}",
        unrecorded.len(),
        if unrecorded.len() == 1 { "" } else { "s" },
        tier.name(),
        if unrecorded.len() == 1 { "s" } else { "ve" }
    ))
}

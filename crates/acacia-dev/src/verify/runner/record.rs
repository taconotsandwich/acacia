//! Rewrites the recorded passed-test inventories from a completed run.
//!
//! Every measurement comes out of the passed-inventory review a step writes.
//! Reviewers refuse to write one when a test or test process actually failed,
//! so the recorder cannot turn a red green. It does take from a step that failed
//! on inventory drift alone, because once the recorded names are the contract,
//! drift is exactly the failure this command exists to resolve. Anything else —
//! a step that was skipped, timed out, ran while the tree moved, or left no
//! review covering the suites it declared — keeps the inventory it already had,
//! and the run still reports its own failure.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::{Path, PathBuf},
};

use crate::{
    process_helpers::step_inventory_path,
    verify::verify_steps::inventories::{self, InventoryKey, Shard},
};

use super::cache_identity::is_source_stability_failure;

use super::super::{
    evidence::{
        current_host_triple, parse_dotnet_review, parse_libtest_review, DotnetTestTarget,
        EvidencePolicy, LibtestTarget,
    },
    report::StepOutcome,
    step::Step,
};

/// One target's measured passed tests, routed to the shard that owns its step.
struct Observation {
    batch: &'static str,
    key: InventoryKey,
    names: Vec<String>,
}

/// What one section gained and lost, for the summary the operator reads.
struct Change {
    key: InventoryKey,
    added: Vec<String>,
    removed: Vec<String>,
    fresh: bool,
}

pub(super) fn record_passed_inventories(
    root: &Path,
    log_dir: &Path,
    steps: &[Step],
    outcomes: &[(usize, StepOutcome)],
    record_removals: bool,
    output: &mut dyn Write,
) -> Result<(), String> {
    let mut observations = Vec::new();
    let mut withheld = Vec::new();
    for (index, outcome) in outcomes {
        let step = &steps[*index];
        if step.evidence_policy.libtest_target().is_none()
            && dotnet_test_target(&step.evidence_policy).is_none()
        {
            continue;
        }
        let step_id = step.id.as_str();
        let passed = match outcome {
            StepOutcome::Passed => true,
            StepOutcome::Failed(reason) if !is_source_stability_failure(reason) => false,
            _ => {
                withheld.push(format!("{step_id} ({})", outcome.label()));
                continue;
            }
        };
        let batch = inventories::shard_for(step_id)?;
        let found = if let Some(target) = step.evidence_policy.libtest_target() {
            observe_libtest_step(log_dir, *index, step_id, target, batch)
        } else if let Some(target) = dotnet_test_target(&step.evidence_policy) {
            observe_dotnet_step(log_dir, *index, step_id, target, batch)
                .map(|observation| vec![observation])
        } else {
            unreachable!("recordable evidence target disappeared")
        };
        match found {
            Ok(found) => observations.extend(found),
            Err(Refusal(reason)) if passed => return Err(format!("step `{step_id}` {reason}")),
            Err(Refusal(reason)) => withheld.push(format!("{step_id} (failed: {reason})")),
        }
    }
    write_shards(root, observations, record_removals, output)?;
    if !withheld.is_empty() {
        writeln!(
            output,
            "\nheld back {} step{} that did not pass, keeping their recorded inventories:",
            withheld.len(),
            if withheld.len() == 1 { "" } else { "s" }
        )
        .and_then(|()| {
            withheld
                .iter()
                .try_for_each(|step| writeln!(output, "  {step}"))
        })
        .map_err(|error| format!("write withheld passed inventories: {error}"))?;
    }
    Ok(())
}

fn dotnet_test_target(policy: &EvidencePolicy) -> Option<&DotnetTestTarget> {
    match policy {
        EvidencePolicy::DotnetTestTarget(target) => Some(target),
        EvidencePolicy::RequiredCapability(required) => dotnet_test_target(&required.oracle),
        _ => None,
    }
}

/// Why a step yielded nothing to record. On a step that passed this is a hard
/// error, because a passing step must have executed everything it declared. On
/// a step that failed it is only a reason to withhold: a genuine red leaves no
/// review behind, and that is what keeps the recorder from turning one green.
struct Refusal(String);

/// Reads back the review this step wrote and pairs it with the suites the step
/// declared, so a suite that stopped being executed is refused outright rather
/// than a section quietly left behind at its old contents.
fn observe_libtest_step(
    log_dir: &Path,
    index: usize,
    step_id: &str,
    target: &LibtestTarget,
    batch: &'static str,
) -> Result<Vec<Observation>, Refusal> {
    let path = step_inventory_path(log_dir, index, step_id);
    let payload = std::fs::read_to_string(&path).map_err(|error| {
        Refusal(format!(
            "wrote no readable passed-inventory review at {}: {error}",
            path.display()
        ))
    })?;
    let mut reviewed = parse_libtest_review(&payload)
        .map_err(|error| Refusal(format!("wrote {}, which {error}", path.display())))?;
    let mut observations = Vec::new();
    for suite in &target.required_suites {
        let descriptor = suite.descriptor();
        let names = reviewed
            .remove(&descriptor)
            .ok_or_else(|| Refusal(format!("did not execute cargo test target `{descriptor}`")))?;
        observations.push(Observation {
            batch,
            key: InventoryKey {
                step_id: step_id.to_owned(),
                package: suite.package.to_owned(),
                target_key: suite.target.descriptor(),
                host: None,
            },
            names,
        });
    }
    if let Some(undeclared) = reviewed.keys().next() {
        return Err(Refusal(format!(
            "executed undeclared cargo test target `{undeclared}`"
        )));
    }
    Ok(observations)
}

fn observe_dotnet_step(
    log_dir: &Path,
    index: usize,
    step_id: &str,
    target: &DotnetTestTarget,
    batch: &'static str,
) -> Result<Observation, Refusal> {
    let path = step_inventory_path(log_dir, index, step_id);
    let payload = std::fs::read_to_string(&path).map_err(|error| {
        Refusal(format!(
            "wrote no readable passed-inventory review at {}: {error}",
            path.display()
        ))
    })?;
    let names = parse_dotnet_review(&payload)
        .map_err(|error| Refusal(format!("wrote {}, which {error}", path.display())))?;
    let package = target.command.project_name().ok_or_else(|| {
        Refusal(format!(
            "declared project `{}` without a csproj project name",
            target.command.project
        ))
    })?;
    Ok(Observation {
        batch,
        key: InventoryKey {
            step_id: step_id.to_owned(),
            package: package.to_owned(),
            target_key: inventories::DOTNET_TARGET_KEY.to_owned(),
            host: None,
        },
        names,
    })
}

/// One shard's rewritten text, held until every shard has been decided.
struct PendingShard {
    path: PathBuf,
    rendered: String,
    changes: Vec<Change>,
}

/// Builds every shard in memory before writing any of them, so the removal
/// refusal below is one decision over the whole run. Writing as each batch is
/// built would let a removal in the last shard land after earlier shards were
/// already rewritten.
fn write_shards(
    root: &Path,
    observations: Vec<Observation>,
    record_removals: bool,
    output: &mut dyn Write,
) -> Result<(), String> {
    let mut batches: BTreeMap<&'static str, Vec<Observation>> = BTreeMap::new();
    for observation in observations {
        batches
            .entry(observation.batch)
            .or_default()
            .push(observation);
    }
    let mut pending = Vec::new();
    for (batch, observations) in batches {
        let path = inventories::shard_path(root, batch);
        let source = std::fs::read_to_string(&path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        let mut shard = inventories::parse(batch, &source)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let mut changes = Vec::new();
        for observation in observations {
            let key = resolve_key(&shard, observation.key)?;
            changes.extend(apply(&mut shard, key, observation.names));
        }
        let rendered = inventories::render(batch, &shard)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if rendered == source {
            continue;
        }
        pending.push(PendingShard {
            path,
            rendered,
            changes,
        });
    }
    if !record_removals {
        if let Some(refusal) = refuse_removals(&pending, output)? {
            return Err(refusal);
        }
    }
    for PendingShard {
        path,
        rendered,
        changes,
    } in pending
    {
        std::fs::write(&path, rendered)
            .map_err(|error| format!("write {}: {error}", path.display()))?;
        write_changes("recorded", &path, &changes, output)?;
    }
    Ok(())
}

/// A recording may only grow a section on its own authority: a test that
/// stopped running is the failure the inventories exist to catch, so erasing
/// its name has to be a decision rather than a side effect. Nothing is written
/// when this refuses, not even a section that only grew.
fn refuse_removals(
    pending: &[PendingShard],
    output: &mut dyn Write,
) -> Result<Option<String>, String> {
    let dropping = pending
        .iter()
        .filter(|shard| {
            shard
                .changes
                .iter()
                .any(|change| !change.removed.is_empty())
        })
        .collect::<Vec<_>>();
    if dropping.is_empty() {
        return Ok(None);
    }
    writeln!(
        output,
        "\nrecording preview: this run would drop recorded test names; nothing was written"
    )
    .map_err(|error| format!("write refused passed inventories: {error}"))?;
    for shard in &dropping {
        write_changes("would record", &shard.path, &shard.changes, output)?;
    }
    let sections = dropping
        .iter()
        .flat_map(|shard| shard.changes.iter())
        .filter(|change| !change.removed.is_empty())
        .map(|change| inventories::describe(&change.key))
        .collect::<BTreeSet<_>>();
    Ok(Some(format!(
        "recording would drop names from {}; pass --record-removals to authorise it",
        sections.into_iter().collect::<Vec<_>>().join(", ")
    )))
}

/// Whether a suite is recorded once or once per host is a human's call, so the
/// recorder fills whichever form the file already carries and only decides for
/// a suite nobody has recorded yet.
fn resolve_key(shard: &Shard, key: InventoryKey) -> Result<InventoryKey, String> {
    if shard.contains_key(&key) {
        return Ok(key);
    }
    let split_per_host = shard.keys().any(|recorded| {
        recorded.step_id == key.step_id
            && recorded.package == key.package
            && recorded.target_key == key.target_key
    });
    if !split_per_host {
        return Ok(key);
    }
    let host = current_host_triple().ok_or_else(|| {
        format!(
            "{} is recorded per host, and this host is not one the verifier models",
            inventories::describe(&key)
        )
    })?;
    Ok(InventoryKey {
        host: Some(host.to_owned()),
        ..key
    })
}

fn apply(shard: &mut Shard, key: InventoryKey, names: Vec<String>) -> Option<Change> {
    let previous = shard.insert(key.clone(), names.clone());
    let fresh = previous.is_none();
    let previous = previous.unwrap_or_default();
    let recorded = previous.iter().map(String::as_str).collect::<BTreeSet<_>>();
    let observed = names.iter().map(String::as_str).collect::<BTreeSet<_>>();
    let added = observed
        .difference(&recorded)
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    let removed = recorded
        .difference(&observed)
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    (fresh || !added.is_empty() || !removed.is_empty()).then_some(Change {
        key,
        added,
        removed,
        fresh,
    })
}

/// Names every test that moved, because the whole point of storing names rather
/// than a digest is that a drift report can say which test it was.
fn write_changes(
    heading: &str,
    path: &Path,
    changes: &[Change],
    output: &mut dyn Write,
) -> Result<(), String> {
    writeln!(output, "\n{heading} {}", path.display())
        .and_then(|()| {
            changes.iter().try_for_each(|change| {
                let Change {
                    key,
                    added,
                    removed,
                    fresh,
                } = change;
                writeln!(
                    output,
                    "  {} +{} -{}{}",
                    inventories::describe(key),
                    added.len(),
                    removed.len(),
                    if *fresh { " (first recording)" } else { "" }
                )?;
                if *fresh {
                    return Ok(());
                }
                added
                    .iter()
                    .try_for_each(|name| writeln!(output, "    + {name}"))?;
                removed
                    .iter()
                    .try_for_each(|name| writeln!(output, "    - {name}"))
            })
        })
        .map_err(|error| format!("write recorded passed inventories: {error}"))
}

#[cfg(test)]
#[path = "record/tests.rs"]
mod tests;

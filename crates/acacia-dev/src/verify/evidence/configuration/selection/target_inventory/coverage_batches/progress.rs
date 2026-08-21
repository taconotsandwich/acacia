use std::collections::{BTreeMap, BTreeSet};

use super::super::{command_selection, libtest_target};
use super::{CoverageBatch, DeferredTargetClass};
use crate::verify::{HostPlatform, Step, StepKind};

const EXPECTED_INCOMPLETE_COUNTS: &[(CoverageBatch, usize)] = &[
    (CoverageBatch::E9, 4),
    (CoverageBatch::E10, 4),
    (CoverageBatch::E11, 6),
    (CoverageBatch::E12, 2),
];

pub(super) fn validate(
    assignments: &BTreeMap<String, CoverageBatch>,
    deferred: &BTreeMap<String, DeferredTargetClass>,
    incomplete: &BTreeMap<String, DeferredTargetClass>,
    deferred_source: &str,
    incomplete_source: &str,
    steps: &[Step],
) -> Result<(), String> {
    validate_incomplete_registry(
        assignments,
        deferred,
        incomplete,
        deferred_source,
        incomplete_source,
    )?;
    let active_packages = validate_breadth_steps(assignments, steps)?;
    validate_active_batches(assignments, deferred, incomplete, &active_packages)
}

fn validate_incomplete_registry(
    assignments: &BTreeMap<String, CoverageBatch>,
    deferred: &BTreeMap<String, DeferredTargetClass>,
    incomplete: &BTreeMap<String, DeferredTargetClass>,
    deferred_source: &str,
    incomplete_source: &str,
) -> Result<(), String> {
    let deferred_records = parse_records(deferred_source);
    let incomplete_records = parse_records(incomplete_source);
    for (target, class) in incomplete {
        if deferred.get(target) != Some(class) {
            return Err(format!(
                "explicit incomplete target `{target}` is absent or has a different class in the live deferred ledger"
            ));
        }
        let deferred_rationale = deferred_records
            .get(target.as_str())
            .expect("validated deferred target has a record");
        let incomplete_rationale = incomplete_records
            .get(target.as_str())
            .expect("validated incomplete target has a record");
        if deferred_rationale != incomplete_rationale {
            return Err(format!(
                "explicit incomplete target `{target}` has different rationales in the two ledgers"
            ));
        }
    }

    let actual_counts = incomplete
        .keys()
        .map(|target| target_package(target))
        .map(|package| {
            assignments
                .get(package)
                .copied()
                .ok_or_else(|| format!("incomplete target package `{package}` has no batch"))
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .fold(BTreeMap::new(), |mut counts, batch| {
            *counts.entry(batch).or_default() += 1;
            counts
        });
    let expected_counts = EXPECTED_INCOMPLETE_COUNTS
        .iter()
        .copied()
        .collect::<BTreeMap<_, _>>();
    if actual_counts != expected_counts {
        return Err(format!(
            "explicit incomplete target ratchet changed; expected={expected_counts:?}, actual={actual_counts:?}"
        ));
    }
    let actual_classes = incomplete
        .values()
        .fold(BTreeMap::new(), |mut counts, class| {
            *counts.entry(*class).or_default() += 1;
            counts
        });
    let expected_classes = BTreeMap::from([
        (DeferredTargetClass::IntegrationTest, 1),
        (DeferredTargetClass::Bench, 13),
        (DeferredTargetClass::Example, 2),
    ]);
    if actual_classes != expected_classes {
        return Err(format!(
            "explicit incomplete target classes changed; expected={expected_classes:?}, actual={actual_classes:?}"
        ));
    }
    Ok(())
}

fn validate_breadth_steps(
    assignments: &BTreeMap<String, CoverageBatch>,
    steps: &[Step],
) -> Result<BTreeMap<CoverageBatch, BTreeSet<String>>, String> {
    let mut active = BTreeMap::<CoverageBatch, BTreeSet<String>>::new();
    for step in steps {
        let Some(batch) = breadth_batch(step.id.as_str())? else {
            continue;
        };
        if step.kind != StepKind::HostRequired(HostPlatform::MacOsAarch64) {
            return Err(format!(
                "breadth step `{}` must be scoped to Apple Silicon macOS",
                step.id.as_str()
            ));
        }
        if libtest_target(&step.evidence_policy).is_none() {
            return Err(format!(
                "breadth step `{}` must use existing exact libtest evidence",
                step.id.as_str()
            ));
        }
        let selection = command_selection(&step.args)
            .map_err(|error| format!("breadth step `{}`: {error}", step.id.as_str()))?;
        let packages = selection
            .cargo
            .packages
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if packages.len() != 1 || packages.len() != selection.cargo.packages.len() {
            return Err(format!(
                "breadth step `{}` must select one exact Cargo package, found {packages:?}",
                step.id.as_str()
            ));
        }
        let package = *packages.first().expect("one package");
        let assigned = assignments.get(package).ok_or_else(|| {
            format!(
                "breadth step `{}` names unassigned package `{package}`",
                step.id.as_str()
            )
        })?;
        if *assigned != batch {
            return Err(format!(
                "breadth step `{}` belongs to {batch:?}, but package `{package}` is assigned to {assigned:?}",
                step.id.as_str()
            ));
        }
        active.entry(batch).or_default().insert(package.to_owned());
    }
    Ok(active)
}

fn validate_active_batches(
    assignments: &BTreeMap<String, CoverageBatch>,
    deferred: &BTreeMap<String, DeferredTargetClass>,
    incomplete: &BTreeMap<String, DeferredTargetClass>,
    active_packages: &BTreeMap<CoverageBatch, BTreeSet<String>>,
) -> Result<(), String> {
    for (batch, actual_packages) in active_packages {
        let expected_packages = assignments
            .iter()
            .filter_map(|(package, assigned)| (*assigned == *batch).then_some(package.clone()))
            .collect::<BTreeSet<_>>();
        if *actual_packages != expected_packages {
            return Err(format!(
                "activated breadth batch {batch:?} does not execute every assigned package; expected={expected_packages:?}, actual={actual_packages:?}"
            ));
        }
        let remaining = deferred
            .keys()
            .filter(|target| assignments.get(target_package(target)).copied() == Some(*batch))
            .cloned()
            .collect::<BTreeSet<_>>();
        let allowed = incomplete
            .keys()
            .filter(|target| assignments.get(target_package(target)).copied() == Some(*batch))
            .cloned()
            .collect::<BTreeSet<_>>();
        if remaining != allowed {
            return Err(format!(
                "activated breadth batch {batch:?} retains unreviewed omissions or drops reviewed incompletes; expected={allowed:?}, actual={remaining:?}"
            ));
        }
    }
    Ok(())
}

fn breadth_batch(step_id: &str) -> Result<Option<CoverageBatch>, String> {
    let Some(rest) = step_id.strip_prefix("breadth.") else {
        return Ok(None);
    };
    let Some((batch, identity)) = rest.split_once('.') else {
        return Err(format!(
            "breadth step ID `{step_id}` must have `breadth.<batch>.<identity>` form"
        ));
    };
    if identity.is_empty() {
        return Err(format!("breadth step ID `{step_id}` has no identity"));
    }
    let canonical = batch.to_ascii_uppercase();
    CoverageBatch::parse(&canonical)
        .map(Some)
        .ok_or_else(|| format!("breadth step ID `{step_id}` has unknown batch `{batch}`"))
}

fn target_package(target: &str) -> &str {
    target.split_once(':').expect("validated target").0
}

fn parse_records(source: &str) -> BTreeMap<&str, &str> {
    source
        .lines()
        .map(|line| line.split_once('\t').expect("validated target record"))
        .collect()
}

#[cfg(test)]
#[path = "../../../../../../tests/verify/evidence/configuration/selection/target_inventory/coverage_batches/progress/mod.rs"]
mod tests;

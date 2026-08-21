use std::collections::{BTreeMap, BTreeSet};

use super::super::{
    options::filter_steps,
    schedule::{validate_catalog_schedule, ArtifactProducerIndex},
    step::Step,
};

pub(super) fn select_steps(
    catalog_steps: &[Step],
    only: &[String],
    skip: &[String],
) -> Result<Vec<Step>, String> {
    validate_steps(catalog_steps)?;
    let selected = filter_steps(catalog_steps.to_vec(), only, skip)?;
    require_selected_dependencies(catalog_steps, &selected)?;
    Ok(selected)
}

/// The catalog is checked whole, so a missing declared dependency can only come
/// from the operator's own filter. Running a step without its `.after()`
/// predecessor or an earlier workspace-artifact producer produces a red that
/// describes the missing fixture rather than the step under test.
fn require_selected_dependencies(catalog_steps: &[Step], steps: &[Step]) -> Result<(), String> {
    let selected = steps
        .iter()
        .map(|step| step.id.as_str())
        .collect::<BTreeSet<_>>();
    let dropped = steps
        .iter()
        .flat_map(|step| {
            step.dependencies
                .iter()
                .copied()
                .filter(|dependency| !selected.contains(dependency))
                .map(|dependency| (step.id.as_str(), dependency))
        })
        .collect::<BTreeSet<_>>();
    if !dropped.is_empty() {
        let edges = dropped
            .iter()
            .map(|(step, dependency)| format!("`{step}` runs after `{dependency}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let includes = dropped
            .iter()
            .map(|(_, dependency)| format!("--only={dependency}"))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(" ");
        return Err(format!(
            "this selection excludes steps that selected steps declared they run after: {edges}; add {includes} or widen the filter"
        ));
    }

    require_selected_artifact_producers(catalog_steps, steps)
}

fn require_selected_artifact_producers(
    catalog_steps: &[Step],
    steps: &[Step],
) -> Result<(), String> {
    let catalog_indices = catalog_steps
        .iter()
        .enumerate()
        .map(|(index, step)| (step.id.as_str(), index))
        .collect::<BTreeMap<_, _>>();
    let catalog_producers = ArtifactProducerIndex::new(catalog_steps);
    let selected_producers = ArtifactProducerIndex::new(steps);
    for (consumer_index, step) in steps.iter().enumerate() {
        let catalog_index = catalog_indices
            .get(step.id.as_str())
            .copied()
            .expect("selected verifier steps come from the catalog");
        for required in &step.required_artifacts {
            if selected_producers
                .nearest_before(required.path, consumer_index)
                .is_some()
            {
                continue;
            }
            if let Some(producer_index) =
                catalog_producers.nearest_before(required.path, catalog_index)
            {
                let producer = catalog_steps[producer_index].id.as_str();
                return Err(format!(
                    "this selection excludes steps that produce workspace artifacts selected steps require: `{}` requires `{}` produced by `{producer}`; add --only={producer} or widen the filter",
                    step.id.as_str(),
                    required.path
                ));
            } else if let Some(producer_index) = catalog_producers.first(required.path) {
                return Err(format!(
                    "this selection includes `{}`, which requires workspace artifact `{}` from `{}`, but that producer does not precede it in the catalog",
                    step.id.as_str(),
                    required.path,
                    catalog_steps[producer_index].id.as_str()
                ));
            } else {
                return Err(format!(
                    "this selection includes `{}`, which requires workspace artifact `{}`, but no verifier step in the catalog produces it",
                    step.id.as_str(),
                    required.path
                ));
            }
        }
    }
    Ok(())
}

fn validate_steps(steps: &[Step]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for step in steps {
        if !ids.insert(step.id.as_str()) {
            return Err(format!("duplicate verifier step ID `{}`", step.id.as_str()));
        }
        if let Some(reason) = step.configuration_error() {
            return Err(format!("{} ({}): {reason}", step.name, step.id.as_str()));
        }
    }
    validate_catalog_schedule(steps)?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/verify/runner/catalog/mod.rs"]
mod tests;

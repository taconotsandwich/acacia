use std::collections::{BTreeMap, BTreeSet};

use super::{
    options::VerifyTier,
    step::{Step, StepResource},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StepSchedule {
    pub(crate) dependencies: Vec<usize>,
    pub(crate) exclusive_resources: Vec<StepResource>,
}

#[derive(Default)]
struct ArtifactScheduleState {
    last_writer: Option<usize>,
    readers_since_writer: BTreeSet<usize>,
}

pub(super) struct ArtifactProducerIndex {
    indices_by_path: BTreeMap<String, Vec<usize>>,
}

impl ArtifactProducerIndex {
    pub(super) fn new(steps: &[Step]) -> Self {
        let mut indices_by_path = BTreeMap::<String, Vec<usize>>::new();
        for (index, step) in steps.iter().enumerate() {
            for artifact in step
                .produced_artifacts
                .iter()
                .chain(&step.evidence_artifacts)
            {
                indices_by_path
                    .entry(artifact.path.to_ascii_lowercase())
                    .or_default()
                    .push(index);
            }
        }
        Self { indices_by_path }
    }

    pub(super) fn nearest_before(&self, path: &str, consumer_index: usize) -> Option<usize> {
        self.indices_by_path
            .get(&path.to_ascii_lowercase())?
            .iter()
            .rev()
            .copied()
            .find(|producer_index| *producer_index < consumer_index)
    }

    pub(super) fn first(&self, path: &str) -> Option<usize> {
        self.indices_by_path
            .get(&path.to_ascii_lowercase())?
            .first()
            .copied()
    }
}

pub(crate) fn step_schedules(steps: &[Step]) -> Vec<StepSchedule> {
    let indices = steps
        .iter()
        .enumerate()
        .map(|(index, step)| (step.id.as_str(), index))
        .collect::<BTreeMap<_, _>>();

    let mut last_resource_claimants = BTreeMap::new();
    let mut artifact_states = BTreeMap::<String, ArtifactScheduleState>::new();
    steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let mut dependencies = step
                .dependencies
                .iter()
                .filter_map(|dependency| indices.get(dependency).copied())
                .collect::<BTreeSet<_>>();
            for required in &step.required_artifacts {
                let state = artifact_states
                    .entry(required.path.to_ascii_lowercase())
                    .or_default();
                if let Some(producer) = state.last_writer {
                    dependencies.insert(producer);
                }
                state.readers_since_writer.insert(index);
            }
            for produced in step
                .produced_artifacts
                .iter()
                .chain(&step.evidence_artifacts)
            {
                let state = artifact_states
                    .entry(produced.path.to_ascii_lowercase())
                    .or_default();
                dependencies.extend(state.last_writer);
                dependencies.append(&mut state.readers_since_writer);
                state.last_writer = Some(index);
            }
            let exclusive_resources = step.scheduling_resources();
            for resource in &exclusive_resources {
                if let Some(previous) = last_resource_claimants.insert(*resource, index) {
                    dependencies.insert(previous);
                }
            }
            dependencies.remove(&index);
            StepSchedule {
                dependencies: dependencies.into_iter().collect(),
                exclusive_resources,
            }
        })
        .collect()
}

/// The tiers that hold a step and the steps it waits for in any of them.
#[derive(Default)]
pub(crate) struct StepPlacement {
    pub(crate) tiers: Vec<&'static str>,
    pub(crate) after: Vec<&'static str>,
}

// A step waits for its explicit dependencies and for the nearest producer of
// each artifact it requires. Exclusive resources only serialize steps, and no
// generated step rewrites an artifact another step reads, so neither adds a wait.
pub(crate) fn step_placements() -> BTreeMap<&'static str, StepPlacement> {
    let mut placements = BTreeMap::<&'static str, StepPlacement>::new();
    for &tier in VerifyTier::ALL {
        let steps = tier.steps();
        let indices = steps
            .iter()
            .enumerate()
            .map(|(index, step)| (step.id.as_str(), index))
            .collect::<BTreeMap<_, _>>();
        let artifact_producers = ArtifactProducerIndex::new(&steps);
        for (index, step) in steps.iter().enumerate() {
            let mut waits = step
                .dependencies
                .iter()
                .filter_map(|dependency| indices.get(dependency).copied())
                .collect::<BTreeSet<_>>();
            waits.extend(
                step.required_artifacts
                    .iter()
                    .filter_map(|required| artifact_producers.nearest_before(required.path, index)),
            );
            let placement = placements.entry(step.id.as_str()).or_default();
            placement.tiers.push(tier.name());
            for wait in waits {
                let id = steps[wait].id.as_str();
                if !placement.after.contains(&id) {
                    placement.after.push(id);
                }
            }
        }
    }
    placements
}

pub(crate) fn validate_catalog_schedule(steps: &[Step]) -> Result<(), String> {
    let indices = steps
        .iter()
        .enumerate()
        .map(|(index, step)| (step.id.as_str(), index))
        .collect::<BTreeMap<_, _>>();
    let artifact_producers = ArtifactProducerIndex::new(steps);
    for (index, step) in steps.iter().enumerate() {
        for dependency in &step.dependencies {
            let Some(dependency_index) = indices.get(dependency).copied() else {
                return Err(format!(
                    "{} ({}) depends on missing verifier step `{dependency}`",
                    step.name,
                    step.id.as_str()
                ));
            };
            if dependency_index >= index {
                return Err(format!(
                    "{} ({}) depends on `{dependency}`, which must precede it in the catalog",
                    step.name,
                    step.id.as_str()
                ));
            }
        }
        for required in &step.required_artifacts {
            if artifact_producers
                .nearest_before(required.path, index)
                .is_some()
            {
                continue;
            }
            let Some(producer_index) = artifact_producers.first(required.path) else {
                return Err(format!(
                    "{} ({}) depends on missing verifier step producing artifact `{}`",
                    step.name,
                    step.id.as_str(),
                    required.path
                ));
            };
            return Err(format!(
                "{} ({}) depends on `{}` for artifact `{}`, which must precede it in the catalog",
                step.name,
                step.id.as_str(),
                steps[producer_index].id.as_str(),
                required.path
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/verify/schedule/mod.rs"]
mod tests;

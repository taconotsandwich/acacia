use std::collections::{BTreeMap, BTreeSet};

use super::step::{Step, StepResource};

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
mod tests {
    use super::*;
    use crate::verify::{StepKind, UiPlatform, VerifyTier};

    #[test]
    fn artifact_dependencies_bind_to_the_nearest_prior_producer() {
        let first = Step::command("fixture.first", "first", "true", vec![])
            .producing_workspace_artifact("target/shared.bin");
        let first_consumer = Step::command("fixture.first-use", "first use", "true", vec![])
            .requiring_workspace_artifact("target/shared.bin");
        let second = Step::command("fixture.second", "second", "true", vec![])
            .producing_workspace_artifact("target/shared.bin");
        let second_consumer = Step::command("fixture.second-use", "second use", "true", vec![])
            .requiring_workspace_artifact("target/shared.bin");

        let schedules = step_schedules(&[first, first_consumer, second, second_consumer]);

        assert_eq!(schedules[1].dependencies, vec![0]);
        assert_eq!(schedules[2].dependencies, vec![0, 1]);
        assert_eq!(schedules[3].dependencies, vec![2]);
    }

    #[test]
    fn artifact_dependencies_use_portable_path_matching() {
        let producer = Step::command("fixture.producer", "producer", "true", vec![])
            .producing_workspace_artifact("target/Fixture.bin");
        let consumer = Step::command("fixture.consumer", "consumer", "true", vec![])
            .requiring_workspace_artifact("TARGET/fixture.bin");

        let schedules = step_schedules(&[producer, consumer]);

        assert_eq!(schedules[1].dependencies, vec![0]);
    }

    #[test]
    fn an_artifact_read_write_configuration_error_does_not_self_depend() {
        let step = Step::command("fixture.invalid", "invalid", "true", vec![])
            .requiring_workspace_artifact("target/shared.bin")
            .producing_workspace_artifact("target/shared.bin");
        assert!(step.configuration_error().is_some());

        let schedules = step_schedules(&[step]);

        assert!(schedules[0].dependencies.is_empty());
    }

    /// Schedules are indices into the slice they were built from, so an edge
    /// pointing outside it has nothing to name. Whether such a slice is allowed
    /// to run at all is decided in `select_steps`, which refuses it.
    #[test]
    fn a_schedule_drops_an_edge_pointing_outside_the_steps_it_was_given() {
        let producer = Step::command("fixture.producer", "producer", "true", vec![]);
        let consumer =
            Step::command("fixture.consumer", "consumer", "true", vec![]).after("fixture.producer");
        validate_catalog_schedule(&[producer, consumer.clone()]).unwrap();

        let schedules = step_schedules(&[consumer]);

        assert!(schedules[0].dependencies.is_empty());
    }

    #[test]
    fn catalog_dependencies_must_exist_and_precede_their_consumers() {
        let missing =
            Step::command("fixture.consumer", "consumer", "true", vec![]).after("fixture.missing");
        assert!(validate_catalog_schedule(&[missing])
            .unwrap_err()
            .contains("missing verifier step"));

        let consumer =
            Step::command("fixture.consumer", "consumer", "true", vec![]).after("fixture.producer");
        let producer = Step::command("fixture.producer", "producer", "true", vec![]);
        assert!(validate_catalog_schedule(&[consumer, producer])
            .unwrap_err()
            .contains("must precede"));
    }

    #[test]
    fn a_required_artifact_without_a_producer_is_rejected() {
        let consumer = Step::command("fixture.consumer", "consumer", "true", vec![])
            .requiring_workspace_artifact("target/missing.bin");

        let error = validate_catalog_schedule(&[consumer]).unwrap_err();

        assert!(error.contains("missing verifier step"), "{error}");
        assert!(error.contains("target/missing.bin"), "{error}");
    }

    #[test]
    fn an_artifact_producer_after_its_consumer_is_rejected() {
        let consumer = Step::command("fixture.consumer", "consumer", "true", vec![])
            .requiring_workspace_artifact("target/shared.bin");
        let producer = Step::command("fixture.producer", "producer", "true", vec![])
            .producing_workspace_artifact("target/shared.bin");

        let error = validate_catalog_schedule(&[consumer, producer]).unwrap_err();

        assert!(error.contains("fixture.producer"), "{error}");
        assert!(error.contains("target/shared.bin"), "{error}");
        assert!(error.contains("must precede"), "{error}");
    }

    #[test]
    fn scheduling_resources_include_implicit_and_explicit_exclusions() {
        let dotnet = Step::command("fixture.dotnet", "dotnet", "dotnet", vec!["test"]);
        assert_eq!(
            dotnet.scheduling_resources(),
            vec![StepResource::DotnetOutput]
        );

        let gpu_device = Step::command("fixture.gpu", "gpu", "true", vec![])
            .with_env("ACACIA_REQUIRE_GPU", "1")
            .with_env("ACACIA_REQUIRE_TARGET_DEVICE", "1")
            .using_exclusive_resource(StepResource::CoreClr);
        assert_eq!(
            gpu_device.scheduling_resources(),
            vec![
                StepResource::CoreClr,
                StepResource::GpuAdapter,
                StepResource::TargetDevice,
            ]
        );

        let ui = Step {
            kind: StepKind::UiSessionRequired(UiPlatform::MacOs),
            ..Step::command("fixture.ui", "ui", "true", vec![])
        };
        assert_eq!(ui.scheduling_resources(), vec![StepResource::UiSession]);
    }

    #[test]
    fn exclusive_resources_form_catalog_order_dependencies() {
        let first = Step::command("fixture.first", "first", "true", vec![])
            .using_exclusive_resource(StepResource::RuntimeWasm);
        let unrelated = Step::command("fixture.unrelated", "unrelated", "true", vec![]);
        let second = Step::command("fixture.second", "second", "true", vec![])
            .using_exclusive_resource(StepResource::RuntimeWasm);

        let schedules = step_schedules(&[first, unrelated, second]);

        assert_eq!(schedules[2].dependencies, vec![0]);
    }

    #[test]
    fn every_real_tier_has_unique_ids_and_a_valid_schedule() {
        for tier in VerifyTier::ALL {
            let steps = tier.steps();
            let ids = steps
                .iter()
                .map(|step| step.id.as_str())
                .collect::<BTreeSet<_>>();
            assert_eq!(ids.len(), steps.len(), "{} has duplicate IDs", tier.name());
            validate_catalog_schedule(&steps).unwrap_or_else(|reason| {
                panic!("{} has an invalid schedule: {reason}", tier.name())
            });
            assert_eq!(step_schedules(&steps).len(), steps.len());
        }
    }
}

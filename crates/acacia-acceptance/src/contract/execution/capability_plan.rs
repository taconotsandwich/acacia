use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
};

use super::{
    preflight::preflight_runner_capability_values, runner_capability, CapabilityPreflightOutcome,
    CapabilityPreflightStatus, CapabilityProbeLease, CapabilityProbeRegistry, ExecutionPartition,
};
use crate::contract::{ScenarioCapability, ScenarioExecutionId, ScenarioMetadata};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityExecutionDecision {
    execution_id: ScenarioExecutionId,
    status: CapabilityPreflightStatus,
    outcomes: Vec<CapabilityPreflightOutcome>,
}

impl CapabilityExecutionDecision {
    fn new(execution_id: ScenarioExecutionId, outcomes: Vec<CapabilityPreflightOutcome>) -> Self {
        let status = decision_status(&outcomes);
        Self {
            execution_id,
            status,
            outcomes,
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        execution_id: ScenarioExecutionId,
        outcomes: Vec<CapabilityPreflightOutcome>,
    ) -> Self {
        Self::new(execution_id, outcomes)
    }

    #[must_use]
    pub const fn execution_id(&self) -> &ScenarioExecutionId {
        &self.execution_id
    }

    #[must_use]
    pub const fn status(&self) -> CapabilityPreflightStatus {
        self.status
    }

    #[must_use]
    pub fn outcomes(&self) -> &[CapabilityPreflightOutcome] {
        &self.outcomes
    }

    #[must_use]
    pub const fn qualifies_execution(&self) -> bool {
        matches!(self.status, CapabilityPreflightStatus::Available)
    }

    pub fn available_leases(&self) -> impl Iterator<Item = &CapabilityProbeLease> {
        self.outcomes.iter().filter_map(|outcome| match outcome {
            CapabilityPreflightOutcome::Available { probe, .. } => Some(probe),
            CapabilityPreflightOutcome::Unavailable { .. }
            | CapabilityPreflightOutcome::Failed { .. } => None,
        })
    }

    pub(crate) fn revalidate_complete_descendant_containment(&self) -> Result<bool, String> {
        let mut matching = self.outcomes.iter().filter(|outcome| {
            outcome_requirement(outcome).capability
                == ScenarioCapability::CompleteDescendantContainment
        });
        let Some(outcome) = matching.next() else {
            return Ok(false);
        };
        if matching.next().is_some() {
            return Err(
                "complete-descendant-containment has more than one execution outcome".to_owned(),
            );
        }
        match outcome {
            CapabilityPreflightOutcome::Available { probe, .. } => probe
                .validate_complete_descendant_containment()
                .map(|()| true),
            CapabilityPreflightOutcome::Unavailable { .. }
            | CapabilityPreflightOutcome::Failed { .. } => Err(
                "scenario execution reached teardown without an available complete-descendant \
                 containment lease"
                    .to_owned(),
            ),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityExecutionPlan {
    decisions: BTreeMap<ScenarioExecutionId, CapabilityExecutionDecision>,
    available_ids: BTreeSet<ScenarioExecutionId>,
}

impl CapabilityExecutionPlan {
    #[must_use]
    pub const fn available_ids(&self) -> &BTreeSet<ScenarioExecutionId> {
        &self.available_ids
    }

    #[must_use]
    pub fn decision(
        &self,
        execution_id: &ScenarioExecutionId,
    ) -> Option<&CapabilityExecutionDecision> {
        self.decisions.get(execution_id)
    }

    #[must_use]
    pub fn decisions(&self) -> impl ExactSizeIterator<Item = &CapabilityExecutionDecision> {
        self.decisions.values()
    }
}

pub fn plan_runner_capability_environment(
    metadata: &[ScenarioMetadata],
    partition: &ExecutionPartition,
    probes: &CapabilityProbeRegistry,
) -> Result<CapabilityExecutionPlan, String> {
    plan_runner_capability_values(metadata, partition, probes, |name| std::env::var_os(name))
}

pub(crate) fn plan_runner_capability_values(
    metadata: &[ScenarioMetadata],
    partition: &ExecutionPartition,
    probes: &CapabilityProbeRegistry,
    declaration_value: impl FnMut(&str) -> Option<OsString>,
) -> Result<CapabilityExecutionPlan, String> {
    let selected = validate_selected_metadata(metadata, partition)?;
    let required_capabilities = selected
        .values()
        .flat_map(BTreeSet::iter)
        .copied()
        .collect::<BTreeSet<_>>();
    let requirements = required_capabilities
        .iter()
        .copied()
        .map(runner_capability)
        .collect::<Vec<_>>();
    let union_summary =
        preflight_runner_capability_values(&requirements, probes, declaration_value);
    let union_outcomes = union_summary
        .outcomes()
        .iter()
        .map(|outcome| (outcome_requirement(outcome).capability, outcome.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut decisions = BTreeMap::new();
    let mut available_ids = BTreeSet::new();
    for (execution_id, capabilities) in selected {
        let outcomes = capabilities
            .iter()
            .map(|capability| {
                union_outcomes
                    .get(capability)
                    .expect("selected capability must have one union preflight outcome")
                    .clone()
            })
            .collect();
        let decision = CapabilityExecutionDecision::new(execution_id.clone(), outcomes);
        if decision.qualifies_execution() {
            available_ids.insert(execution_id.clone());
        }
        decisions.insert(execution_id, decision);
    }
    Ok(CapabilityExecutionPlan {
        decisions,
        available_ids,
    })
}

fn validate_selected_metadata(
    metadata: &[ScenarioMetadata],
    partition: &ExecutionPartition,
) -> Result<BTreeMap<ScenarioExecutionId, BTreeSet<ScenarioCapability>>, String> {
    if !partition.target.is_automated() {
        return Err("manual execution has no automated runner capability plan".to_owned());
    }
    let mut scenario_ids = BTreeSet::new();
    let mut inventory_execution_ids = BTreeSet::new();
    let mut selected = BTreeMap::new();
    for scenario in metadata {
        if !scenario_ids.insert(scenario.scenario_id.as_str().to_owned()) {
            return Err(format!(
                "duplicate scenario `{}` in capability execution inventory",
                scenario.scenario_id
            ));
        }
        let execution_ids = scenario.execution_ids();
        for execution_id in &execution_ids {
            if !inventory_execution_ids.insert(execution_id.clone()) {
                return Err(format!(
                    "duplicate execution identity `{execution_id}` in capability execution \
                     inventory"
                ));
            }
        }
        if partition
            .scenario_ids
            .contains(scenario.scenario_id.as_str())
        {
            if !partition.target.matches(scenario) {
                return Err(format!(
                    "scenario `{}` does not match capability execution target {}",
                    scenario.scenario_id, partition.target
                ));
            }
            for execution_id in execution_ids {
                selected.insert(execution_id, scenario.capabilities.clone());
            }
        }
    }
    let selected_ids = selected.keys().cloned().collect::<BTreeSet<_>>();
    if selected_ids != partition.execution_ids {
        let missing = partition
            .execution_ids
            .difference(&selected_ids)
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let unexpected = selected_ids
            .difference(&partition.execution_ids)
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        return Err(format!(
            "capability metadata does not exactly match the execution partition; \
             missing={missing:?}, unexpected={unexpected:?}"
        ));
    }
    let selected_scenario_ids = selected_ids
        .iter()
        .map(|execution_id| execution_id.scenario_id().as_str().to_owned())
        .collect::<BTreeSet<_>>();
    if selected_scenario_ids != partition.scenario_ids {
        return Err(format!(
            "capability execution partition scenario identities do not match its execution \
             identities; scenarios={:?}, execution_scenarios={selected_scenario_ids:?}",
            partition.scenario_ids
        ));
    }
    if selected != partition.execution_capabilities {
        return Err(
            "capability metadata declarations drifted from the exact execution partition"
                .to_owned(),
        );
    }
    Ok(selected)
}

fn decision_status(outcomes: &[CapabilityPreflightOutcome]) -> CapabilityPreflightStatus {
    if outcomes
        .iter()
        .any(|outcome| outcome.status() == CapabilityPreflightStatus::Failed)
    {
        CapabilityPreflightStatus::Failed
    } else if outcomes
        .iter()
        .any(|outcome| outcome.status() == CapabilityPreflightStatus::Unavailable)
    {
        CapabilityPreflightStatus::Unavailable
    } else {
        CapabilityPreflightStatus::Available
    }
}

const fn outcome_requirement(outcome: &CapabilityPreflightOutcome) -> &super::RunnerCapability {
    match outcome {
        CapabilityPreflightOutcome::Available { requirement, .. }
        | CapabilityPreflightOutcome::Unavailable { requirement, .. }
        | CapabilityPreflightOutcome::Failed { requirement, .. } => requirement,
    }
}

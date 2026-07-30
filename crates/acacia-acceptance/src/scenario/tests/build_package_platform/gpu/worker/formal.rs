use super::{run_gpu_worker_with_timeout, GpuWorkerArtifact, GpuWorkerCase, WORKER_TIMEOUT};
use crate::{
    CapabilityExecutionDecision, CapabilityPreflightOutcome, CapabilityPreflightStatus,
    ScenarioCapability,
};

use super::super::{gpu_lease, required_gpu_decision};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FormalGpuWorkerOutcome {
    Completed(GpuWorkerArtifact),
    Unavailable(CapabilityExecutionDecision),
}

pub(crate) fn run_formal_gpu_worker(case: GpuWorkerCase) -> Result<FormalGpuWorkerOutcome, String> {
    let scenario_id = case.formal_scenario_id().ok_or_else(|| {
        format!(
            "GPU worker case `{}` is a non-formal local exercise",
            case.as_str()
        )
    })?;
    let decision = required_gpu_decision(scenario_id)?;
    dispatch_formal_gpu_worker(case, decision, || {
        run_gpu_worker_with_timeout(case, WORKER_TIMEOUT)
    })
}

fn dispatch_formal_gpu_worker(
    case: GpuWorkerCase,
    decision: CapabilityExecutionDecision,
    run_worker: impl FnOnce() -> Result<GpuWorkerArtifact, String>,
) -> Result<FormalGpuWorkerOutcome, String> {
    validate_formal_gpu_decision(case, &decision)?;
    match decision.status() {
        CapabilityPreflightStatus::Unavailable => Ok(FormalGpuWorkerOutcome::Unavailable(decision)),
        CapabilityPreflightStatus::Failed => Err(format!(
            "formal GPU preflight failed before worker spawn: {:#?}",
            decision.outcomes()
        )),
        CapabilityPreflightStatus::Available => {
            gpu_lease(&decision)?.gpu_device().map_err(|error| {
                format!("validate retained GPU lease before worker spawn: {error}")
            })?;
            decision
                .revalidate_complete_descendant_containment()
                .map_err(|error| {
                    format!(
                        "validate retained complete-descendant containment before worker spawn: \
                         {error}"
                    )
                })?;
            let result = run_worker();
            let containment = decision
                .revalidate_complete_descendant_containment()
                .map_err(|error| {
                    format!(
                        "validate retained complete-descendant containment after worker drain: \
                         {error}"
                    )
                });
            match (result, containment) {
                (Ok(artifact), Ok(true)) => Ok(FormalGpuWorkerOutcome::Completed(artifact)),
                (Ok(_), Ok(false)) => Err(
                    "formal GPU decision lost complete-descendant containment after worker drain"
                        .to_owned(),
                ),
                (Err(error), Ok(_)) => Err(error),
                (Ok(_), Err(error)) => Err(error),
                (Err(error), Err(containment)) => Err(format!(
                    "{error}; containment revalidation after worker drain also failed: \
                     {containment}"
                )),
            }
        }
    }
}

pub(super) fn validate_formal_gpu_decision(
    case: GpuWorkerCase,
    decision: &CapabilityExecutionDecision,
) -> Result<(), String> {
    let expected_scenario_id = case
        .formal_scenario_id()
        .ok_or_else(|| format!("GPU case `{}` has no formal scenario ID", case.as_str()))?;
    if decision.execution_id().scenario_id().as_str() != expected_scenario_id
        || decision.execution_id().case_id().is_some()
    {
        return Err(format!(
            "formal GPU decision identity `{}` is not ordinary scenario `{expected_scenario_id}`",
            decision.execution_id()
        ));
    }
    let mut gpu = 0_usize;
    let mut containment = 0_usize;
    for outcome in decision.outcomes() {
        let requirement = match outcome {
            CapabilityPreflightOutcome::Available { requirement, .. }
            | CapabilityPreflightOutcome::Unavailable { requirement, .. }
            | CapabilityPreflightOutcome::Failed { requirement, .. } => requirement,
        };
        match requirement.capability {
            ScenarioCapability::Gpu => gpu += 1,
            ScenarioCapability::CompleteDescendantContainment => containment += 1,
            unexpected => {
                return Err(format!(
                    "formal GPU decision contains unexpected `{}` capability",
                    unexpected.as_str()
                ));
            }
        }
    }
    if gpu != 1 || containment != 1 {
        return Err(format!(
            "formal GPU decision requires exactly one GPU and one \
             complete-descendant-containment outcome; observed GPU={gpu}, \
             complete-descendant-containment={containment}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use acacia_process_supervisor::ProcessContainmentGuarantee;

    use super::*;
    use crate::{
        contract::runner_capability, CapabilityPreflightReason, CompleteDescendantContainmentFacts,
        GherkinScenarioId, ProcessContainmentBackend, ScenarioExecutionId,
        COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
    };

    #[test]
    fn typed_unavailable_containment_prevents_formal_gpu_worker_spawn() {
        let facts = CompleteDescendantContainmentFacts::new(
            ProcessContainmentGuarantee::CompleteDescendantTree,
            Some(ProcessContainmentGuarantee::ProcessGroupOnly),
            ProcessContainmentBackend::UnixProcessGroup,
            COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
        )
        .unwrap();
        let decision = CapabilityExecutionDecision::for_test(
            ScenarioExecutionId::ordinary(
                GherkinScenarioId::parse("gpu-quadrant-readback-001").unwrap(),
            ),
            vec![
                CapabilityPreflightOutcome::Unavailable {
                    requirement: runner_capability(ScenarioCapability::Gpu),
                    reason: CapabilityPreflightReason::ProbeUnavailable {
                        probe_id: "gpu-device".to_owned(),
                        reason: "fixture GPU is unavailable".to_owned(),
                    },
                },
                CapabilityPreflightOutcome::Unavailable {
                    requirement: runner_capability(
                        ScenarioCapability::CompleteDescendantContainment,
                    ),
                    reason: CapabilityPreflightReason::InsufficientGuarantee {
                        probe_id: "process-containment".to_owned(),
                        facts,
                    },
                },
            ],
        );
        let invoked = Cell::new(false);

        let outcome = dispatch_formal_gpu_worker(GpuWorkerCase::QuadrantReadback, decision, || {
            invoked.set(true);
            Err("formal GPU worker must not be spawned".to_owned())
        })
        .unwrap();

        let FormalGpuWorkerOutcome::Unavailable(retained) = outcome else {
            panic!("typed unavailable preflight must be retained");
        };
        assert_eq!(retained.status(), CapabilityPreflightStatus::Unavailable);
        assert!(!invoked.get());
    }
}

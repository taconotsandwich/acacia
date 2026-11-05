use crate::{
    AcceptanceEnvironment, AutomationMode, CapabilityPreflightOutcome, CapabilityProbeLease,
    ExecutionTarget, ScenarioCapability, collect_host_capability_probes,
    contract::runner_capability,
    preflight_runner_capability_environment,
    scenario::reviewed_gpu::{
        GpuIdentityArtifact, GpuReadbackSession, GpuWorkerArtifact, GpuWorkerCase, GpuWorkerResult,
        publish_worker_result, run_with_gpu_lease, worker_paths,
    },
    validate_runner_capability_declaration_environment,
};

#[test]
#[ignore = "subprocess helper selected exactly by the scenario-owned GPU adapter"]
fn gpu_readback_worker() {
    let (case, result_path) = worker_paths();
    let lease = required_gpu_lease().expect("retain exact GPU worker lease");
    let identity = GpuIdentityArtifact::from_lease(&lease).expect("project GPU worker identity");
    let probe_id = lease.probe_id().to_owned();
    let (result, teardown) = match case {
        GpuWorkerCase::QuadrantReadback => {
            let (observation, teardown) =
                run_with_gpu_lease(&lease, |session: &mut GpuReadbackSession| {
                    session.render_quadrants()
                })
                .expect("execute exact GPU quadrant readback");
            (GpuWorkerResult::QuadrantReadback { observation }, teardown)
        }
        GpuWorkerCase::ResizeIntegrity => {
            let (observation, teardown) =
                run_with_gpu_lease(&lease, |session: &mut GpuReadbackSession| {
                    session.render_resize_transition()
                })
                .expect("execute exact GPU resize readback");
            (GpuWorkerResult::ResizeIntegrity { observation }, teardown)
        }
    };
    let artifact = GpuWorkerArtifact::new(case, probe_id, identity, result, teardown)
        .expect("construct canonical GPU worker artifact");
    publish_worker_result(&result_path, &artifact).expect("publish canonical GPU worker artifact");
}

fn required_gpu_lease() -> Result<CapabilityProbeLease, String> {
    let requirement = runner_capability(ScenarioCapability::Gpu);
    validate_runner_capability_declaration_environment(requirement)
        .map_err(|error| format!("GPU worker declaration: {error:?}"))?;
    let probes = collect_host_capability_probes(
        &[requirement],
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Gpu),
    )
    .map_err(|error| format!("collect GPU worker capability: {error}"))?;
    let preflight = preflight_runner_capability_environment(&[requirement], &probes);
    let [outcome] = preflight.outcomes() else {
        return Err(format!(
            "GPU worker preflight returned {} outcomes instead of one",
            preflight.outcomes().len()
        ));
    };
    match outcome {
        CapabilityPreflightOutcome::Available { probe, .. } => Ok(probe.clone()),
        CapabilityPreflightOutcome::Unavailable { reason, .. } => {
            Err(format!("GPU worker capability is unavailable: {reason:?}"))
        }
        CapabilityPreflightOutcome::Failed { reason, .. } => {
            Err(format!("GPU worker capability probe failed: {reason:?}"))
        }
    }
}

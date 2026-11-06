use crate::{
    AcceptanceEnvironment, AutomationMode, CapabilityPreflightOutcome, CapabilityPreflightStatus,
    ExecutionTarget, ScenarioCapability, collect_host_capability_probes,
    contract::runner_capability, preflight_runner_capability_environment,
    qualify_quadrant_readback, validate_runner_capability_declaration_environment,
};

mod worker;

const FAILURE_CONTROL: &str = "injected GPU session failure after texture allocation";

#[test]
fn gpu_failure_path_closes_the_session_and_preserves_the_retained_lease() {
    let Some(lease) = available_gpu_lease() else {
        return;
    };
    let failure = crate::scenario::reviewed_gpu::run_with_gpu_lease(&lease, |session| {
        session.create_failure_control_texture()?;
        Err::<(), String>(FAILURE_CONTROL.to_owned())
    })
    .expect_err("injected GPU failure must remain observable");
    assert_eq!(failure, FAILURE_CONTROL);

    let (followup, teardown) =
        crate::scenario::reviewed_gpu::run_with_gpu_lease(&lease, |session| {
            session.render_quadrants()
        })
        .expect("retained GPU lease must remain usable after failure cleanup");
    qualify_quadrant_readback(&followup)
        .expect("the follow-up readback must satisfy the independent CPU reference");
    assert_eq!(teardown.remaining_texture_count, 0);
    assert!(!teardown.device_lost);
    assert!(teardown.submission_drain_completed);
}

fn available_gpu_lease() -> Option<crate::CapabilityProbeLease> {
    let requirement = runner_capability(ScenarioCapability::Gpu);
    let declared = validate_runner_capability_declaration_environment(requirement)
        .is_ok()
        .then_some(requirement)
        .into_iter()
        .collect::<Vec<_>>();
    let probes = collect_host_capability_probes(
        &declared,
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Gpu),
    )
    .expect("collect optional GPU capability");
    let preflight = preflight_runner_capability_environment(&[requirement], &probes);
    let [outcome] = preflight.outcomes() else {
        panic!("GPU preflight must contain exactly one outcome");
    };
    match outcome {
        CapabilityPreflightOutcome::Available { probe, .. } => Some(probe.clone()),
        CapabilityPreflightOutcome::Unavailable { .. } => {
            assert_eq!(outcome.status(), CapabilityPreflightStatus::Unavailable);
            None
        }
        CapabilityPreflightOutcome::Failed { reason, .. } => {
            panic!("GPU capability probe failed: {reason:?}")
        }
    }
}

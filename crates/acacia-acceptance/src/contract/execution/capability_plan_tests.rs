use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    path::PathBuf,
    rc::Rc,
};

use acacia_validation::GherkinScenarioId;

use super::{
    capability_plan::plan_runner_capability_values, CapabilityExecutionPlan,
    CapabilityPreflightOutcome, CapabilityPreflightReason, CapabilityPreflightStatus,
    CapabilityProbeFacts, CapabilityProbeLease, CapabilityProbeRegistry, ExecutionPartition,
    ExecutionTarget, COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV, DOTNET_CAPABILITY_ENV,
    GPU_CAPABILITY_ENV, NATIVE_FFI_CAPABILITY_ENV,
};
use crate::contract::{
    CompleteDescendantContainmentFacts, ProcessContainmentBackend, ScenarioAdapter,
    ScenarioCapability, ScenarioCaseId, ScenarioCaseMetadata, ScenarioExecutionId,
    ScenarioMetadata, TestAuthorityScenario, COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
};
use crate::ProcessContainmentGuarantee;

fn metadata(
    scenario_id: &str,
    adapters: impl IntoIterator<Item = ScenarioAdapter>,
    capabilities: impl IntoIterator<Item = ScenarioCapability>,
) -> ScenarioMetadata {
    let mut metadata = TestAuthorityScenario::HeadlessA.metadata();
    metadata.scenario_id =
        GherkinScenarioId::parse(scenario_id).expect("test scenario ID must be canonical");
    metadata.scenario = scenario_id.to_owned();
    metadata.adapters = adapters.into_iter().collect();
    metadata.capabilities = capabilities.into_iter().collect();
    metadata
}

fn outline_metadata(scenario_id: &str, case_ids: &[&str]) -> ScenarioMetadata {
    let mut metadata = metadata(
        scenario_id,
        [ScenarioAdapter::GpuReadback],
        [ScenarioCapability::Gpu],
    );
    metadata.cases = case_ids
        .iter()
        .enumerate()
        .map(|(index, case_id)| {
            ScenarioCaseMetadata::reviewed(
                ScenarioCaseId::parse(*case_id).expect("test case ID must be canonical"),
                index + 1,
            )
            .expect("test row ordinal must be positive")
        })
        .collect();
    metadata
}

fn gpu_lease() -> CapabilityProbeLease {
    CapabilityProbeLease::from_probe(
        ScenarioCapability::Gpu,
        "wgpu-adapter",
        CapabilityProbeFacts::Gpu {
            backend_id: 1,
            backend_name: "metal".to_owned(),
            adapter_backend_index: 0,
            adapter_name: "Metal adapter".to_owned(),
            device_class: acacia_gpu::DeviceClass::Integrated,
            vendor_id: None,
            device_id: None,
            driver: None,
            selection_attempt_count: 1,
        },
        Cell::new(7),
    )
    .expect("GPU lease fixture must be valid")
}

fn native_ffi_lease() -> CapabilityProbeLease {
    CapabilityProbeLease::from_probe(
        ScenarioCapability::NativeFfi,
        "native-loader",
        CapabilityProbeFacts::NativeFfi {
            library_path: PathBuf::from("/tmp/libacacia-managed-test"),
            loaded_symbol: "acacia_managed_init".to_owned(),
            abi_marker: acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1,
        },
        Cell::new(11),
    )
    .expect("native FFI lease fixture must be valid")
}

fn plan_with_declarations(
    metadata: &[ScenarioMetadata],
    partition: &ExecutionPartition,
    probes: &CapabilityProbeRegistry,
    declarations: &[(&str, &str)],
) -> Result<CapabilityExecutionPlan, String> {
    let declarations = declarations
        .iter()
        .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
        .collect::<BTreeMap<_, _>>();
    plan_runner_capability_values(metadata, partition, probes, |name| {
        declarations.get(name).cloned()
    })
}

fn ordinary_id(scenario_id: &str) -> ScenarioExecutionId {
    ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse(scenario_id).expect("test scenario ID must be canonical"),
    )
}

#[test]
fn mixed_capability_decisions_are_scoped_to_each_execution_identity() {
    let free = metadata("capability-free-001", [ScenarioAdapter::RuntimePlay], []);
    let gpu = metadata(
        "capability-gpu-001",
        [ScenarioAdapter::GpuReadback],
        [ScenarioCapability::Gpu],
    );
    let dotnet = metadata(
        "capability-dotnet-001",
        [ScenarioAdapter::ManagedCoreclr],
        [ScenarioCapability::NativeFfi, ScenarioCapability::Dotnet],
    );
    let metadata = [free, gpu, dotnet];
    let partition =
        ExecutionPartition::from_metadata(&metadata, ExecutionTarget::from_metadata(&metadata[0]))
            .expect("test partition must be valid");
    let mut probes = CapabilityProbeRegistry::default();
    probes
        .register_available(gpu_lease())
        .expect("GPU probe must register");
    probes
        .register_available(native_ffi_lease())
        .expect("native FFI probe must register");
    probes
        .register_failed(
            ScenarioCapability::Dotnet,
            "coreclr-host",
            "runtime handshake failed",
        )
        .expect(".NET probe failure must register");

    let plan = plan_with_declarations(
        &metadata,
        &partition,
        &probes,
        &[
            (GPU_CAPABILITY_ENV, "1"),
            (NATIVE_FFI_CAPABILITY_ENV, "1"),
            (DOTNET_CAPABILITY_ENV, "1"),
        ],
    )
    .expect("valid metadata and partition must plan");

    let free_id = ordinary_id("capability-free-001");
    let gpu_id = ordinary_id("capability-gpu-001");
    let dotnet_id = ordinary_id("capability-dotnet-001");
    let free = plan
        .decision(&free_id)
        .expect("capability-free decision must exist");
    assert_eq!(free.status(), CapabilityPreflightStatus::Available);
    assert!(free.outcomes().is_empty());
    assert_eq!(
        free.available_leases().collect::<Vec<_>>(),
        Vec::<&CapabilityProbeLease>::new()
    );
    let gpu = plan.decision(&gpu_id).expect("GPU decision must exist");
    assert_eq!(gpu.status(), CapabilityPreflightStatus::Available);
    assert!(matches!(
        gpu.outcomes(),
        [CapabilityPreflightOutcome::Available { requirement, probe }]
            if requirement.capability == ScenarioCapability::Gpu
                && probe.probe_id() == "wgpu-adapter"
    ));
    let dotnet = plan.decision(&dotnet_id).expect(".NET decision must exist");
    assert_eq!(dotnet.status(), CapabilityPreflightStatus::Failed);
    assert!(matches!(
        dotnet.outcomes(),
        [
            CapabilityPreflightOutcome::Available { requirement, .. },
            CapabilityPreflightOutcome::Failed {
                requirement: failed_requirement,
                reason: CapabilityPreflightReason::ProbeFailed {
                    probe_id,
                    reason,
                },
            },
        ] if requirement.capability == ScenarioCapability::NativeFfi
            && failed_requirement.capability == ScenarioCapability::Dotnet
            && probe_id == "coreclr-host"
            && reason == "runtime handshake failed"
    ));
    assert_eq!(plan.available_ids(), &BTreeSet::from([free_id, gpu_id]));
}

#[test]
fn missing_opt_in_and_missing_probe_have_distinct_terminal_decisions() {
    let missing_opt_in = metadata(
        "capability-missing-opt-in-001",
        [ScenarioAdapter::GpuReadback],
        [ScenarioCapability::Gpu],
    );
    let missing_probe = metadata(
        "capability-missing-probe-001",
        [ScenarioAdapter::ManagedCoreclr],
        [ScenarioCapability::NativeFfi, ScenarioCapability::Dotnet],
    );
    let metadata = [missing_opt_in, missing_probe];
    let partition =
        ExecutionPartition::from_metadata(&metadata, ExecutionTarget::from_metadata(&metadata[0]))
            .expect("test partition must be valid");
    let mut probes = CapabilityProbeRegistry::default();
    probes
        .register_available(gpu_lease())
        .expect("GPU probe must register");
    probes
        .register_available(native_ffi_lease())
        .expect("native FFI probe must register");

    let plan = plan_with_declarations(
        &metadata,
        &partition,
        &probes,
        &[
            (NATIVE_FFI_CAPABILITY_ENV, "1"),
            (DOTNET_CAPABILITY_ENV, "1"),
        ],
    )
    .expect("valid metadata and partition must plan");

    let unavailable = plan
        .decision(&ordinary_id("capability-missing-opt-in-001"))
        .expect("missing opt-in decision must exist");
    assert_eq!(unavailable.status(), CapabilityPreflightStatus::Unavailable);
    assert!(matches!(
        unavailable.outcomes(),
        [CapabilityPreflightOutcome::Unavailable {
            reason: CapabilityPreflightReason::RunnerDeclarationMissing { .. },
            ..
        }]
    ));
    let failed = plan
        .decision(&ordinary_id("capability-missing-probe-001"))
        .expect("missing probe decision must exist");
    assert_eq!(failed.status(), CapabilityPreflightStatus::Failed);
    assert!(matches!(
        failed.outcomes(),
        [
            CapabilityPreflightOutcome::Available { .. },
            CapabilityPreflightOutcome::Failed {
                reason: CapabilityPreflightReason::ProbeResultMissing,
                ..
            },
        ]
    ));
}

#[test]
fn outline_rows_share_one_union_probe_result_without_losing_row_identity() {
    let outline = outline_metadata("capability-outline-001", &["low-quality", "high-quality"]);
    let metadata = [outline];
    let partition =
        ExecutionPartition::from_metadata(&metadata, ExecutionTarget::from_metadata(&metadata[0]))
            .expect("test partition must be valid");
    let lease = gpu_lease();
    let expected_owner = lease
        .synthetic_owner()
        .expect("test lease must retain its synthetic owner");
    let mut probes = CapabilityProbeRegistry::default();
    probes
        .register_available(lease)
        .expect("GPU probe must register");
    let mut declaration_reads = BTreeMap::<String, usize>::new();

    let plan = plan_runner_capability_values(&metadata, &partition, &probes, |name| {
        *declaration_reads.entry(name.to_owned()).or_default() += 1;
        Some(OsString::from("1"))
    })
    .expect("valid outline metadata must plan");

    assert_eq!(
        declaration_reads,
        BTreeMap::from([(GPU_CAPABILITY_ENV.to_owned(), 1)])
    );
    assert_eq!(plan.available_ids(), partition.execution_ids());
    assert_eq!(plan.available_ids().len(), 2);
    let owners = plan
        .available_ids()
        .iter()
        .map(|execution_id| {
            let decision = plan
                .decision(execution_id)
                .expect("every outline row must have a decision");
            assert_eq!(decision.execution_id(), execution_id);
            let [CapabilityPreflightOutcome::Available { probe, .. }] = decision.outcomes() else {
                panic!("every outline row must retain its available GPU lease");
            };
            probe
                .synthetic_owner()
                .expect("cloned lease must retain its synthetic owner")
        })
        .collect::<Vec<_>>();
    assert!(Rc::ptr_eq(&expected_owner, &owners[0]));
    assert!(Rc::ptr_eq(&owners[0], &owners[1]));
}

#[test]
fn failed_outcome_has_precedence_over_unavailable_for_one_execution_only() {
    let mixed = metadata(
        "capability-precedence-001",
        [ScenarioAdapter::ManagedCoreclr],
        [ScenarioCapability::NativeFfi, ScenarioCapability::Dotnet],
    );
    let free = metadata(
        "capability-precedence-free-001",
        [ScenarioAdapter::RuntimePlay],
        [],
    );
    let metadata = [mixed, free];
    let partition =
        ExecutionPartition::from_metadata(&metadata, ExecutionTarget::from_metadata(&metadata[0]))
            .expect("test partition must be valid");
    let probes = CapabilityProbeRegistry::default();

    let plan = plan_with_declarations(
        &metadata,
        &partition,
        &probes,
        &[(DOTNET_CAPABILITY_ENV, "malformed")],
    )
    .expect("valid metadata and partition must plan");

    let mixed = plan
        .decision(&ordinary_id("capability-precedence-001"))
        .expect("mixed decision must exist");
    assert_eq!(mixed.status(), CapabilityPreflightStatus::Failed);
    assert_eq!(
        mixed
            .outcomes()
            .iter()
            .map(CapabilityPreflightOutcome::status)
            .collect::<Vec<_>>(),
        vec![
            CapabilityPreflightStatus::Unavailable,
            CapabilityPreflightStatus::Failed,
        ]
    );
    assert_eq!(
        plan.decision(&ordinary_id("capability-precedence-free-001"))
            .expect("capability-free decision must exist")
            .status(),
        CapabilityPreflightStatus::Available
    );
}

#[test]
fn unavailable_complete_containment_never_invokes_the_selected_execution_closure() {
    let contained = metadata(
        "capability-containment-unavailable-001",
        [ScenarioAdapter::RuntimePlay],
        [ScenarioCapability::CompleteDescendantContainment],
    );
    let metadata = [contained];
    let partition =
        ExecutionPartition::from_metadata(&metadata, ExecutionTarget::from_metadata(&metadata[0]))
            .expect("containment partition must be valid");
    let facts = CompleteDescendantContainmentFacts::new(
        ProcessContainmentGuarantee::CompleteDescendantTree,
        Some(ProcessContainmentGuarantee::ProcessGroupOnly),
        ProcessContainmentBackend::UnixProcessGroup,
        COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
    )
    .unwrap();
    let mut probes = CapabilityProbeRegistry::default();
    probes
        .register_insufficient_guarantee("complete-descendant-containment", facts)
        .unwrap();
    let plan = plan_with_declarations(
        &metadata,
        &partition,
        &probes,
        &[(COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV, "1")],
    )
    .unwrap();
    let executed = Cell::new(false);

    for execution_id in partition.execution_ids() {
        if plan.available_ids().contains(execution_id) {
            executed.set(true);
        }
    }

    assert!(!executed.get());
    let decision = plan
        .decision(&ordinary_id("capability-containment-unavailable-001"))
        .unwrap();
    assert_eq!(decision.status(), CapabilityPreflightStatus::Unavailable);
}

#[test]
fn metadata_partition_drift_and_duplicate_execution_ids_are_rejected() {
    let ordinary = metadata("capability-drift-001", [ScenarioAdapter::RuntimePlay], []);
    let partition = ExecutionPartition::from_metadata(
        std::slice::from_ref(&ordinary),
        ExecutionTarget::from_metadata(&ordinary),
    )
    .expect("test partition must be valid");
    let mut drifted = ordinary.clone();
    drifted.cases = outline_metadata("capability-drift-001", &["first"]).cases;
    let error = plan_with_declarations(
        &[drifted],
        &partition,
        &CapabilityProbeRegistry::default(),
        &[],
    )
    .expect_err("changed execution identity must be rejected");
    assert!(error.contains("does not exactly match"));

    let mut target_drifted = ordinary.clone();
    target_drifted.environment = crate::contract::AcceptanceEnvironment::Gpu;
    let error = plan_with_declarations(
        &[target_drifted],
        &partition,
        &CapabilityProbeRegistry::default(),
        &[],
    )
    .expect_err("changed execution target must be rejected");
    assert!(error.contains("does not match capability execution target"));

    let mut capability_drifted = ordinary.clone();
    capability_drifted.capabilities = BTreeSet::from([ScenarioCapability::Gpu]);
    let error = plan_with_declarations(
        &[capability_drifted],
        &partition,
        &CapabilityProbeRegistry::default(),
        &[],
    )
    .expect_err("changed capability declarations must be rejected");
    assert!(error.contains("capability metadata declarations drifted"));

    let error = plan_with_declarations(
        &[ordinary.clone(), ordinary],
        &partition,
        &CapabilityProbeRegistry::default(),
        &[],
    )
    .expect_err("duplicate scenario metadata must be rejected");
    assert!(error.contains("duplicate scenario"));

    let outline = outline_metadata("capability-duplicate-row-001", &["first", "second"]);
    let outline_partition = ExecutionPartition::from_metadata(
        std::slice::from_ref(&outline),
        ExecutionTarget::from_metadata(&outline),
    )
    .expect("test outline partition must be valid");
    let mut duplicated = outline;
    duplicated.cases[1] = duplicated.cases[0].clone();
    let error = plan_with_declarations(
        &[duplicated],
        &outline_partition,
        &CapabilityProbeRegistry::default(),
        &[],
    )
    .expect_err("duplicate outline execution identity must be rejected");
    assert!(error.contains("duplicate execution identity"));
}

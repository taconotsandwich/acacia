use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use acacia_script_cs::hosting::hostfxr::Hostfxr;

use super::*;
use crate::executable_artifact::lock_test_environment;
use crate::{
    CapabilityPreflightOutcome, FixtureSourceKind, FixtureWorkspace, GherkinScenarioId,
    ProcessContainmentGuarantee, ScenarioExecutionId, ScenarioProcessRegistry,
    contract::runner_capability, dotnet_tooling::discover_tooling_hostfxr, identify_fixture_source,
};

const WORKER_TIMEOUT: Duration = Duration::from_secs(600);

extern "C" fn native_ffi_marker() -> u32 {
    acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1
}

struct EnvironmentGuard {
    name: &'static str,
    previous: Option<OsString>,
}

impl EnvironmentGuard {
    fn install(worker: &Path) -> Self {
        let name = ExecutableRole::AcceptanceTest.environment_variable();
        let previous = std::env::var_os(name);
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::set_var(name, worker) };
        Self { name, previous }
    }
}

impl Drop for EnvironmentGuard {
    fn drop(&mut self) {
        if let Some(previous) = &self.previous {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::set_var(self.name, previous) };
        } else {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::remove_var(self.name) };
        }
    }
}

fn fixture_workspace() -> FixtureWorkspace {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let identity = identify_fixture_source(
        "managed_runtime",
        FixtureSourceKind::Local,
        &manifest_dir.join("tests/fixtures"),
        &manifest_dir.join("../../samples"),
    )
    .unwrap();
    FixtureWorkspace::copy_from_identity(&identity).unwrap()
}

fn exact_worker_copy(parent: &Path) -> PathBuf {
    let source = std::env::current_exe().unwrap().canonicalize().unwrap();
    let destination = parent.join(ExecutableRole::AcceptanceTest.file_name());
    fs::copy(source, &destination).unwrap();
    destination.canonicalize().unwrap()
}

fn capability_decision() -> CapabilityExecutionDecision {
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("managed-coreclr-adapter-test-001").unwrap(),
    );
    let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
    let native_ffi = CapabilityProbeLease::from_native_ffi_probe(
        "managed-coreclr-native-ffi",
        CapabilityProbeFacts::NativeFfi {
            library_path: executable,
            loaded_symbol: "acacia_ffi_get_abi_version".to_owned(),
            abi_marker: acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1,
        },
        native_ffi_marker,
    )
    .unwrap();
    let host_path = discover_tooling_hostfxr().unwrap().canonicalize().unwrap();
    let runtime_version = host_path
        .parent()
        .and_then(Path::file_name)
        .and_then(OsStr::to_str)
        .unwrap()
        .to_owned();
    let hostfxr = Hostfxr::load(&host_path).unwrap();
    let dotnet = CapabilityProbeLease::from_dotnet_probe(
        "managed-coreclr-dotnet",
        CapabilityProbeFacts::Dotnet {
            host_path,
            runtime_version,
        },
        hostfxr,
    )
    .unwrap();
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
        "managed-coreclr-containment",
        || Some(ProcessContainmentGuarantee::CompleteDescendantTree),
    );
    CapabilityExecutionDecision::for_test(
        execution_id,
        vec![
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::NativeFfi),
                probe: native_ffi,
            },
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::Dotnet),
                probe: dotnet,
            },
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                probe: containment,
            },
        ],
    )
}

#[test]
fn adapter_hosts_and_runs_one_exact_managed_abi_session() {
    let _environment_lock = lock_test_environment();
    let workspace = fixture_workspace();
    let scenario_root = workspace.scenario_root().to_owned();
    let filesystem_root = workspace.working_root().to_owned();
    let worker_source_root = tempfile::tempdir().unwrap();
    let worker = exact_worker_copy(worker_source_root.path());
    let _environment = EnvironmentGuard::install(&worker);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = ManagedCoreclrAdapter::install(
        ClockControl::None,
        RandomnessControl::None,
        &filesystem_root,
        &scenario_root,
        &capability_decision(),
        &mut resources,
    )
    .unwrap();
    let installation = adapter.installation();
    assert_eq!(installation.adapter(), ScenarioAdapter::ManagedCoreclr);
    assert_eq!(installation.filesystem_root(), filesystem_root);
    assert_eq!(installation.clock(), InstalledClockControl::None);
    assert_eq!(installation.randomness(), InstalledRandomnessControl::None);

    let mut invocation = adapter
        .worker_invocation(ManagedWorkerCase::AbiReadiness)
        .unwrap();
    let mut processes = ScenarioProcessRegistry::default();
    let process = processes
        .spawn("managed-abi-readiness-worker", &mut invocation.command)
        .unwrap();
    let status = processes.wait_for_exit(process, WORKER_TIMEOUT).unwrap();
    let artifact = adapter.complete_worker(&invocation, status).unwrap();
    assert_eq!(artifact.case, ManagedWorkerCase::AbiReadiness);
    assert_eq!(artifact.clock, ManagedClockArtifact::None);

    let terminate = processes.terminate_all();
    assert!(terminate.failures.is_empty(), "{:?}", terminate.failures);
    let reap = processes.reap_all();
    assert!(reap.failures.is_empty(), "{:?}", reap.failures);
    assert!(processes.all_reaped());
    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
    workspace.remove().unwrap();
    assert!(!scenario_root.exists());
}

#[test]
fn managed_lifecycle_clock_is_the_exact_reviewed_fraction() {
    let installed = installed_clock(ClockControl::Fixed(
        crate::FixedTimestep::parse("1/60").unwrap(),
    ))
    .unwrap();
    assert_eq!(
        installed,
        ManagedClockArtifact::reviewed_for(ManagedWorkerCase::Lifecycle)
    );
    assert_ne!(
        installed,
        ManagedClockArtifact::reviewed_for(ManagedWorkerCase::AbiReadiness)
    );
}

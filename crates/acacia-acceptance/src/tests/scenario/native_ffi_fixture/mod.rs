
use std::{
    ffi::OsString,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::{
    contract::runner_capability, CapabilityPreflightOutcome, CapabilityProbeFacts,
    GherkinScenarioId, ProcessContainmentGuarantee, ScenarioExecutionId,
};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

extern "C" fn native_marker() -> u32 {
    acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1
}

struct TestRoot {
    root: PathBuf,
    scenario_root: PathBuf,
    workspace_root: PathBuf,
    worker: PathBuf,
    probe: PathBuf,
}

impl TestRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "acacia-native-ffi-fixture-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let source_root = root.join("source");
        let scenario_root = root.join("scenario");
        let workspace_root = scenario_root.join("project");
        fs::create_dir_all(&source_root).unwrap();
        fs::create_dir_all(&workspace_root).unwrap();
        let worker = source_root.join(ExecutableRole::AcceptanceTest.file_name());
        let probe = source_root.join(ExecutableRole::NativeScriptProbe.file_name());
        fs::write(&worker, b"reviewed acceptance test executable").unwrap();
        fs::write(&probe, b"reviewed native-script probe").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            for path in [&worker, &probe] {
                let mut permissions = path.metadata().unwrap().permissions();
                permissions.set_mode(0o755);
                fs::set_permissions(path, permissions).unwrap();
            }
        }
        Self {
            root: root.canonicalize().unwrap(),
            scenario_root: scenario_root.canonicalize().unwrap(),
            workspace_root: workspace_root.canonicalize().unwrap(),
            worker: worker.canonicalize().unwrap(),
            probe: probe.canonicalize().unwrap(),
        }
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

struct EnvironmentGuard {
    worker: Option<OsString>,
    probe: Option<OsString>,
}

impl EnvironmentGuard {
    fn install(worker: &Path, probe: &Path) -> Self {
        let worker_name = ExecutableRole::AcceptanceTest.environment_variable();
        let probe_name = ExecutableRole::NativeScriptProbe.environment_variable();
        let previous = Self {
            worker: std::env::var_os(worker_name),
            probe: std::env::var_os(probe_name),
        };
        std::env::set_var(worker_name, worker);
        std::env::set_var(probe_name, probe);
        previous
    }
}

impl Drop for EnvironmentGuard {
    fn drop(&mut self) {
        restore_environment(
            ExecutableRole::AcceptanceTest.environment_variable(),
            self.worker.as_ref(),
        );
        restore_environment(
            ExecutableRole::NativeScriptProbe.environment_variable(),
            self.probe.as_ref(),
        );
    }
}

fn restore_environment(name: &str, value: Option<&OsString>) {
    if let Some(value) = value {
        std::env::set_var(name, value);
    } else {
        std::env::remove_var(name);
    }
}

fn capability_decision(executable: &Path) -> CapabilityExecutionDecision {
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("native-ffi-fixture-test-001").unwrap(),
    );
    let native_ffi = CapabilityProbeLease::from_native_ffi_probe(
        "native-ffi",
        CapabilityProbeFacts::NativeFfi {
            library_path: executable.to_owned(),
            loaded_symbol: "acacia_ffi_main_program_marker".to_owned(),
            abi_marker: native_marker(),
        },
        native_marker,
    )
    .unwrap();
    let containment =
        CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
            Some(ProcessContainmentGuarantee::CompleteDescendantTree)
        });
    CapabilityExecutionDecision::for_test(
        execution_id,
        vec![
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::NativeFfi),
                probe: native_ffi,
            },
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                probe: containment,
            },
        ],
    )
}

#[test]
fn fixture_hosts_and_revalidates_exact_worker_and_probe_artifacts() {
    let _environment_lock = crate::executable_artifact::TEST_EXECUTABLE_ENVIRONMENT_LOCK
        .lock()
        .unwrap();
    let fixture = TestRoot::new();
    let _environment = EnvironmentGuard::install(&fixture.worker, &fixture.probe);
    let decision = capability_decision(&fixture.worker);
    let mut resources = ScenarioAdapterResources::default();

    let adapter = NativeFfiFixture::install(
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        &mut resources,
    )
    .unwrap();

    let identity = adapter.identity().unwrap();
    assert_eq!(identity.worker_source_path, fixture.worker);
    assert_eq!(identity.probe_source_path, fixture.probe);
    assert!(identity
        .worker_hosted_path
        .starts_with(&fixture.scenario_root));
    assert!(identity
        .probe_hosted_path
        .starts_with(&fixture.scenario_root));
    assert_eq!(
        identity.worker_byte_length,
        fixture.worker.metadata().unwrap().len()
    );
    assert_eq!(
        identity.probe_byte_length,
        fixture.probe.metadata().unwrap().len()
    );
    assert_eq!(
        adapter.command().unwrap().get_current_dir(),
        Some(fixture.workspace_root.as_path())
    );
    assert_eq!(
        fs::read(adapter.plugin_root().unwrap().join("Cargo.toml")).unwrap(),
        PLUGIN_MANIFEST
    );

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
    assert!(adapter.command().unwrap_err().contains("closed"));
}

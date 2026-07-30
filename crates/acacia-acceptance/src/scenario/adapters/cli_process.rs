use std::{
    cell::RefCell,
    fmt,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use super::{
    platform_build::environment::{prepare_command_environment, set_controlled_command_path},
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{
    executable_artifact::{ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact},
    scenario::ScenarioScope,
    CapabilityExecutionDecision, CapabilityProbeLease, ClockControl, RandomnessControl,
    ScenarioAdapter, ScenarioCapability,
};

const RESOURCE_NAME: &str = "cli-process";

struct CliProcessState {
    retained: RequiredExecutableArtifact,
    hosted: HostedExecutableArtifact,
    containment: CapabilityProbeLease,
    closed: bool,
}

impl CliProcessState {
    fn validate(&self) -> Result<(), String> {
        self.containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate retained process-containment lease: {error}"))?;
        self.retained
            .validate_unchanged()
            .map_err(|error| format!("validate retained Acacia CLI: {error}"))?;
        self.hosted
            .validate_unchanged(&self.retained)
            .map_err(|error| format!("validate hosted Acacia CLI: {error}"))
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario cli-process adapter was already closed".to_owned());
        }
        self.validate()?;
        self.closed = true;
        Ok(())
    }
}

pub struct CliProcessAdapter {
    state: Rc<RefCell<CliProcessState>>,
    filesystem_root: PathBuf,
}

impl fmt::Debug for CliProcessAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, executable) = self.state.try_borrow().map_or((false, None), |state| {
            (
                !state.closed,
                Some(state.hosted.canonical_path().to_path_buf()),
            )
        });
        formatter
            .debug_struct("CliProcessAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .field("executable", &executable)
            .finish()
    }
}

impl CliProcessAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        if !filesystem_root.is_dir() {
            return Err(format!(
                "cli-process filesystem root {} is not an installed scenario directory",
                filesystem_root.display()
            ));
        }
        if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
            return Err(format!(
                "cli-process scenario root {} does not own workspace root {}",
                scenario_root.display(),
                filesystem_root.display()
            ));
        }
        if clock != ClockControl::None {
            return Err("cli-process has no clock consumer or readback".to_owned());
        }
        if randomness != RandomnessControl::None {
            return Err("cli-process has no random-seed consumer or readback".to_owned());
        }
        let containment = exact_containment_lease(decision)?.clone();
        containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate process-containment lease: {error}"))?;
        let retained = RequiredExecutableArtifact::from_environment(ExecutableRole::AcaciaCli)
            .map_err(|error| format!("capture exact Acacia CLI: {error}"))?;
        let hosted = retained
            .copy_into(scenario_root)
            .map_err(|error| format!("host exact Acacia CLI: {error}"))?;
        let state = Rc::new(RefCell::new(CliProcessState {
            retained,
            hosted,
            containment,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario cli-process executable is still borrowed during close".to_owned()
            })?;
            state.close()
        })?;
        Ok(Self {
            state,
            filesystem_root: filesystem_root.to_owned(),
        })
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        InstalledAdapterReport::observed(
            ScenarioAdapter::CliProcess,
            self.filesystem_root.clone(),
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub fn command(&self) -> Result<Command, String> {
        let executable = {
            let state = self
                .state
                .try_borrow()
                .map_err(|_| "scenario cli-process executable is mutably borrowed".to_owned())?;
            if state.closed {
                return Err("scenario cli-process adapter is closed".to_owned());
            }
            state.validate()?;
            state.hosted.canonical_path().to_path_buf()
        };
        let mut command = Command::new(executable);
        prepare_command_environment(&mut command, &self.filesystem_root)?;
        set_controlled_command_path(&mut command, &[])?;
        Ok(command)
    }

    pub fn validate_executable(&self) -> Result<(), String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario cli-process executable is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario cli-process adapter is closed".to_owned());
        }
        state.validate()
    }
}

fn exact_containment_lease(
    decision: &CapabilityExecutionDecision,
) -> Result<&CapabilityProbeLease, String> {
    if !decision.qualifies_execution() {
        return Err(format!(
            "cli-process requires an available capability decision, observed {:?}",
            decision.status()
        ));
    }
    let leases = decision.available_leases().collect::<Vec<_>>();
    match leases.as_slice() {
        [lease] if lease.capability() == ScenarioCapability::CompleteDescendantContainment => {
            Ok(*lease)
        }
        _ => Err(format!(
            "cli-process requires exactly one complete-descendant-containment lease, observed {:?}",
            leases
                .iter()
                .map(|lease| lease.capability().as_str())
                .collect::<Vec<_>>()
        )),
    }
}

impl ScenarioScope {
    pub fn install_cli_process(&mut self) -> Result<(), String> {
        let (declared, clock, randomness, decision) = {
            let plan = self
                .plan
                .as_ref()
                .ok_or_else(|| "cli-process installation requires a scenario plan".to_owned())?;
            (
                plan.metadata().adapters.clone(),
                plan.metadata().clock,
                plan.metadata().randomness,
                plan.capability_decision().clone(),
            )
        };
        if !declared.contains(&ScenarioAdapter::CliProcess) {
            return Err(self.installed_adapters.reject(
                "adapter `cli-process` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.cli_process.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `cli-process` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("cli-process installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match CliProcessAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &decision,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `cli-process`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::CliProcess)?;
        self.cli_process = Some(adapter);
        Ok(())
    }

    pub fn cli_process(&self) -> Result<&CliProcessAdapter, String> {
        self.cli_process
            .as_ref()
            .ok_or_else(|| "cli-process adapter is not installed".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsString,
        fs,
        sync::{
            atomic::{AtomicU64, Ordering},
            Mutex,
        },
    };

    use super::*;
    use crate::{
        contract::runner_capability, CapabilityPreflightOutcome, GherkinScenarioId,
        ScenarioExecutionId,
    };

    static ENVIRONMENT_LOCK: Mutex<()> = Mutex::new(());
    static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

    struct TestRoot {
        root: PathBuf,
        executable: PathBuf,
        scenario_root: PathBuf,
        workspace_root: PathBuf,
    }

    impl TestRoot {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "acacia-cli-process-adapter-{}-{}",
                std::process::id(),
                NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
            ));
            let source_root = root.join("source");
            let scenario_root = root.join("scenario");
            let workspace_root = scenario_root.join("project");
            fs::create_dir_all(&source_root).unwrap();
            fs::create_dir_all(&workspace_root).unwrap();
            let executable = source_root.join(format!("acacia{}", std::env::consts::EXE_SUFFIX));
            fs::write(&executable, b"reviewed Acacia CLI executable").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;

                let mut permissions = executable.metadata().unwrap().permissions();
                permissions.set_mode(0o755);
                fs::set_permissions(&executable, permissions).unwrap();
            }
            Self {
                root: root.canonicalize().unwrap(),
                executable: executable.canonicalize().unwrap(),
                scenario_root: scenario_root.canonicalize().unwrap(),
                workspace_root: workspace_root.canonicalize().unwrap(),
            }
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }

    struct EnvironmentGuard {
        previous: Option<OsString>,
    }

    impl EnvironmentGuard {
        fn install(executable: &Path) -> Self {
            let name = ExecutableRole::AcaciaCli.environment_variable();
            let previous = std::env::var_os(name);
            std::env::set_var(name, executable);
            Self { previous }
        }
    }

    impl Drop for EnvironmentGuard {
        fn drop(&mut self) {
            let name = ExecutableRole::AcaciaCli.environment_variable();
            if let Some(previous) = &self.previous {
                std::env::set_var(name, previous);
            } else {
                std::env::remove_var(name);
            }
        }
    }

    fn containment_decision() -> CapabilityExecutionDecision {
        let execution_id = ScenarioExecutionId::ordinary(
            GherkinScenarioId::parse("cli-process-adapter-test-001").unwrap(),
        );
        let lease =
            CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
                Some(crate::ProcessContainmentGuarantee::CompleteDescendantTree)
            });
        CapabilityExecutionDecision::for_test(
            execution_id,
            vec![CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                probe: lease,
            }],
        )
    }

    #[test]
    fn adapter_hosts_and_revalidates_the_exact_cli_inside_scenario_ownership() {
        let _environment_lock = ENVIRONMENT_LOCK.lock().unwrap();
        let fixture = TestRoot::new();
        let _environment = EnvironmentGuard::install(&fixture.executable);
        let decision = containment_decision();
        let mut resources = ScenarioAdapterResources::default();

        let adapter = CliProcessAdapter::install(
            ClockControl::None,
            RandomnessControl::None,
            &fixture.workspace_root,
            &fixture.scenario_root,
            &decision,
            &mut resources,
        )
        .unwrap();

        let installation = adapter.installation();
        assert_eq!(installation.adapter(), ScenarioAdapter::CliProcess);
        assert_eq!(installation.filesystem_root(), fixture.workspace_root);
        assert_eq!(installation.clock(), InstalledClockControl::None);
        assert_eq!(installation.randomness(), InstalledRandomnessControl::None);
        let command = adapter.command().unwrap();
        assert_eq!(
            command.get_current_dir(),
            Some(fixture.workspace_root.as_path())
        );
        assert_eq!(
            command.get_program(),
            fixture
                .scenario_root
                .join(format!("acacia{}", std::env::consts::EXE_SUFFIX))
        );
        adapter.validate_executable().unwrap();

        let close = resources.close_all();
        assert!(close.failures.is_empty(), "{:?}", close.failures);
        assert!(resources.all_closed());
        assert!(adapter.command().unwrap_err().contains("closed"));
    }
}

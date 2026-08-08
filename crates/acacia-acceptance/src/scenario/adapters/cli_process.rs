use std::{
    cell::RefCell,
    ffi::OsStr,
    fmt,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use super::{
    cargo_process::outer_owner::RetainedOuterProcessOwner,
    platform_build::environment::{
        prepare_command_environment_with_verifier_token, set_controlled_command_path,
    },
    process_boundary::validate_optionally_contained_process_installation,
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{
    executable_artifact::{ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact},
    scenario::ScenarioScope,
    CapabilityExecutionDecision, CapabilityProbeLease, ClockControl, RandomnessControl,
    ScenarioAdapter,
};

const RESOURCE_NAME: &str = "cli-process";

struct CliProcessState {
    retained_cli: RequiredExecutableArtifact,
    hosted_cli: HostedExecutableArtifact,
    retained_import_worker: RequiredExecutableArtifact,
    hosted_import_worker: HostedExecutableArtifact,
    outer_owner: RetainedOuterProcessOwner,
    containment: Option<CapabilityProbeLease>,
    closed: bool,
}

impl CliProcessState {
    fn validate(&self) -> Result<(), String> {
        self.outer_owner.validate_unchanged()?;
        if let Some(containment) = &self.containment {
            containment.validate_complete_descendant_containment()?;
        }
        self.retained_cli
            .validate_unchanged()
            .map_err(|error| format!("validate retained Acacia CLI: {error}"))?;
        self.hosted_cli
            .validate_unchanged(&self.retained_cli)
            .map_err(|error| format!("validate hosted Acacia CLI: {error}"))?;
        self.retained_import_worker
            .validate_unchanged()
            .map_err(|error| format!("validate retained import worker: {error}"))?;
        self.hosted_import_worker
            .validate_unchanged(&self.retained_import_worker)
            .map_err(|error| format!("validate hosted import worker: {error}"))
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
                Some(state.hosted_cli.canonical_path().to_path_buf()),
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
        let outer_owner = RetainedOuterProcessOwner::capture(RESOURCE_NAME)?;
        Self::install_with_outer_owner(
            clock,
            randomness,
            filesystem_root,
            scenario_root,
            decision,
            resources,
            outer_owner,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn install_with_outer_owner(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
        outer_owner: RetainedOuterProcessOwner,
    ) -> Result<Self, String> {
        let containment = validate_optionally_contained_process_installation(
            RESOURCE_NAME,
            clock,
            randomness,
            filesystem_root,
            scenario_root,
            decision,
        )?;
        outer_owner.validate_unchanged()?;
        let retained_cli = RequiredExecutableArtifact::from_environment(ExecutableRole::AcaciaCli)
            .map_err(|error| format!("capture exact Acacia CLI: {error}"))?;
        let hosted_cli = retained_cli
            .copy_into(scenario_root)
            .map_err(|error| format!("host exact Acacia CLI: {error}"))?;
        let retained_import_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
                .map_err(|error| format!("capture exact import worker: {error}"))?;
        let hosted_import_worker = retained_import_worker
            .copy_into(scenario_root)
            .map_err(|error| format!("host exact import worker: {error}"))?;
        let state = Rc::new(RefCell::new(CliProcessState {
            retained_cli,
            hosted_cli,
            retained_import_worker,
            hosted_import_worker,
            outer_owner,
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
        let (executable, import_worker, outer_process_token) = {
            let state = self
                .state
                .try_borrow()
                .map_err(|_| "scenario cli-process executable is mutably borrowed".to_owned())?;
            if state.closed {
                return Err("scenario cli-process adapter is closed".to_owned());
            }
            state.validate()?;
            (
                state.hosted_cli.canonical_path().to_path_buf(),
                state.hosted_import_worker.canonical_path().to_path_buf(),
                state.outer_owner.token().map(OsStr::to_os_string),
            )
        };
        let mut command = Command::new(executable);
        prepare_command_environment_with_verifier_token(
            &mut command,
            &self.filesystem_root,
            outer_process_token.as_deref(),
        )?;
        command.env(
            ExecutableRole::ImportWorker.environment_variable(),
            import_worker,
        );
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
        cell::Cell,
        ffi::OsString,
        fs,
        rc::Rc,
        sync::{
            atomic::{AtomicU64, Ordering},
            Mutex,
        },
    };

    use super::*;
    use crate::{
        contract::runner_capability, CapabilityPreflightOutcome, GherkinScenarioId,
        ProcessContainmentGuarantee, ScenarioCapability, ScenarioExecutionId,
    };

    static ENVIRONMENT_LOCK: Mutex<()> = Mutex::new(());
    static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

    struct TestRoot {
        root: PathBuf,
        executable: PathBuf,
        import_worker: PathBuf,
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
            let import_worker = source_root.join(format!(
                "acacia-import-worker{}",
                std::env::consts::EXE_SUFFIX
            ));
            fs::write(&import_worker, b"reviewed Acacia import worker executable").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;

                for path in [&executable, &import_worker] {
                    let mut permissions = path.metadata().unwrap().permissions();
                    permissions.set_mode(0o755);
                    fs::set_permissions(path, permissions).unwrap();
                }
            }
            Self {
                root: root.canonicalize().unwrap(),
                executable: executable.canonicalize().unwrap(),
                import_worker: import_worker.canonicalize().unwrap(),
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
        previous_cli: Option<OsString>,
        previous_import_worker: Option<OsString>,
    }

    impl EnvironmentGuard {
        fn install(executable: &Path, import_worker: &Path) -> Self {
            let cli_name = ExecutableRole::AcaciaCli.environment_variable();
            let import_worker_name = ExecutableRole::ImportWorker.environment_variable();
            let previous_cli = std::env::var_os(cli_name);
            let previous_import_worker = std::env::var_os(import_worker_name);
            std::env::set_var(cli_name, executable);
            std::env::set_var(import_worker_name, import_worker);
            Self {
                previous_cli,
                previous_import_worker,
            }
        }
    }

    impl Drop for EnvironmentGuard {
        fn drop(&mut self) {
            let cli_name = ExecutableRole::AcaciaCli.environment_variable();
            if let Some(previous) = &self.previous_cli {
                std::env::set_var(cli_name, previous);
            } else {
                std::env::remove_var(cli_name);
            }
            let import_worker_name = ExecutableRole::ImportWorker.environment_variable();
            if let Some(previous) = &self.previous_import_worker {
                std::env::set_var(import_worker_name, previous);
            } else {
                std::env::remove_var(import_worker_name);
            }
        }
    }

    fn capability_free_decision() -> CapabilityExecutionDecision {
        let execution_id = ScenarioExecutionId::ordinary(
            GherkinScenarioId::parse("cli-process-adapter-test-001").unwrap(),
        );
        CapabilityExecutionDecision::for_test(execution_id, Vec::new())
    }

    fn contained_decision(
        observed: Rc<Cell<Option<ProcessContainmentGuarantee>>>,
    ) -> CapabilityExecutionDecision {
        let execution_id = ScenarioExecutionId::ordinary(
            GherkinScenarioId::parse("cli-process-contained-test-001").unwrap(),
        );
        let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
            "containment",
            move || observed.get(),
        );
        CapabilityExecutionDecision::for_test(
            execution_id,
            vec![CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                probe: containment,
            }],
        )
    }

    #[test]
    fn adapter_hosts_and_revalidates_the_exact_cli_inside_scenario_ownership() {
        let _environment_lock = ENVIRONMENT_LOCK.lock().unwrap();
        let fixture = TestRoot::new();
        let _environment = EnvironmentGuard::install(&fixture.executable, &fixture.import_worker);
        let decision = capability_free_decision();
        let mut resources = ScenarioAdapterResources::default();

        let adapter = CliProcessAdapter::install_with_outer_owner(
            ClockControl::None,
            RandomnessControl::None,
            &fixture.workspace_root,
            &fixture.scenario_root,
            &decision,
            &mut resources,
            RetainedOuterProcessOwner::for_test(RESOURCE_NAME),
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
        assert!(command.get_envs().any(|(name, value)| {
            name == ExecutableRole::ImportWorker.environment_variable()
                && value
                    == Some(
                        fixture
                            .scenario_root
                            .join(format!(
                                "acacia-import-worker{}",
                                std::env::consts::EXE_SUFFIX
                            ))
                            .as_os_str(),
                    )
        }));
        adapter.validate_executable().unwrap();

        let close = resources.close_all();
        assert!(close.failures.is_empty(), "{:?}", close.failures);
        assert!(resources.all_closed());
        assert!(adapter.command().unwrap_err().contains("closed"));

        let contained_fixture = TestRoot::new();
        let _contained_environment = EnvironmentGuard::install(
            &contained_fixture.executable,
            &contained_fixture.import_worker,
        );
        let observed = Rc::new(Cell::new(Some(
            ProcessContainmentGuarantee::CompleteDescendantTree,
        )));
        let decision = contained_decision(Rc::clone(&observed));
        let mut contained_resources = ScenarioAdapterResources::default();
        let contained = CliProcessAdapter::install_with_outer_owner(
            ClockControl::None,
            RandomnessControl::None,
            &contained_fixture.workspace_root,
            &contained_fixture.scenario_root,
            &decision,
            &mut contained_resources,
            RetainedOuterProcessOwner::for_test(RESOURCE_NAME),
        )
        .unwrap();
        contained.validate_executable().unwrap();
        observed.set(None);
        assert!(contained
            .validate_executable()
            .unwrap_err()
            .contains("guarantee drifted"));
        observed.set(Some(ProcessContainmentGuarantee::CompleteDescendantTree));
        let close = contained_resources.close_all();
        assert!(close.failures.is_empty(), "{:?}", close.failures);
    }
}

use std::{
    cell::RefCell,
    ffi::OsStr,
    fmt,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use super::{
    cargo_process::{outer_owner::RetainedOuterProcessOwner, RetainedRustToolchain},
    platform_build::environment::{
        prepare_command_environment_with_verifier_token, set_controlled_command_path,
    },
    process_boundary::validate_cli_process_installation,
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
const RETAINED_CARGO_BYTE_LENGTH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_BYTE_LENGTH");
const RETAINED_CARGO_HOME: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_HOME");
const RETAINED_CARGO_PATH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_PATH");
const RETAINED_CARGO_SHA256: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_SHA256");
const RETAINED_RUSTC_BYTE_LENGTH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_RUSTC_BYTE_LENGTH");
const RETAINED_RUSTC_PATH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_RUSTC_PATH");
const RETAINED_RUSTC_SHA256: &str = env!("ACACIA_ACCEPTANCE_RETAINED_RUSTC_SHA256");

struct CliProcessState {
    retained_cli: RequiredExecutableArtifact,
    hosted_cli: HostedExecutableArtifact,
    retained_import_worker: RequiredExecutableArtifact,
    hosted_import_worker: HostedExecutableArtifact,
    outer_owner: RetainedOuterProcessOwner,
    capability_leases: Vec<CapabilityProbeLease>,
    toolchain: RetainedRustToolchain,
    closed: bool,
}

impl CliProcessState {
    fn validate(&self) -> Result<(), String> {
        self.outer_owner.validate_unchanged()?;
        for lease in &self.capability_leases {
            match lease.capability() {
                crate::ScenarioCapability::CompleteDescendantContainment => {
                    lease.validate_complete_descendant_containment()?;
                }
                crate::ScenarioCapability::NativeFfi => {
                    lease.native_ffi_marker()?;
                }
                crate::ScenarioCapability::BareToolchain => {
                    lease.bare_toolchain()?;
                }
                capability => {
                    return Err(format!(
                        "cli-process retained unexpected `{}` capability lease",
                        capability.as_str()
                    ));
                }
            }
        }
        self.toolchain.validate_unchanged()?;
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
        let capability_leases = validate_cli_process_installation(
            RESOURCE_NAME,
            clock,
            randomness,
            filesystem_root,
            scenario_root,
            decision,
        )?;
        outer_owner.validate_unchanged()?;
        let toolchain = RetainedRustToolchain::capture_expected(
            PathBuf::from(RETAINED_CARGO_PATH),
            PathBuf::from(RETAINED_RUSTC_PATH),
            RETAINED_CARGO_BYTE_LENGTH,
            RETAINED_CARGO_SHA256,
            RETAINED_RUSTC_BYTE_LENGTH,
            RETAINED_RUSTC_SHA256,
        )?;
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
            capability_leases,
            toolchain,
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
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub fn command(&self) -> Result<Command, String> {
        let (executable, import_worker, outer_process_token, toolchain_directories) = {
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
                state.toolchain.command_directories()?,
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
        command
            .env("CARGO_HOME", RETAINED_CARGO_HOME)
            .env("CARGO_BUILD_JOBS", "4")
            .env("CARGO_NET_OFFLINE", "true")
            .env("RUSTC", RETAINED_RUSTC_PATH);
        set_controlled_command_path(&mut command, &toolchain_directories)?;
        Ok(command)
    }

    pub(in crate::scenario) fn cargo_command(&self) -> Result<Command, String> {
        let (cargo, outer_process_token, toolchain_directories) = {
            let state = self
                .state
                .try_borrow()
                .map_err(|_| "scenario cli-process executable is mutably borrowed".to_owned())?;
            if state.closed {
                return Err("scenario cli-process adapter is closed".to_owned());
            }
            state.validate()?;
            (
                state.toolchain.cargo_path().to_path_buf(),
                state.outer_owner.token().map(OsStr::to_os_string),
                state.toolchain.command_directories()?,
            )
        };
        let mut command = Command::new(cargo);
        prepare_command_environment_with_verifier_token(
            &mut command,
            &self.filesystem_root,
            outer_process_token.as_deref(),
        )?;
        command
            .env("CARGO_HOME", RETAINED_CARGO_HOME)
            .env("CARGO_BUILD_JOBS", "4")
            .env("CARGO_NET_OFFLINE", "true")
            .env("RUSTC", RETAINED_RUSTC_PATH);
        set_controlled_command_path(&mut command, &toolchain_directories)?;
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
#[path = "../../tests/scenario/adapters/cli_process/mod.rs"]
mod tests;

use std::{
    cell::RefCell,
    ffi::OsStr,
    fmt,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl, ScenarioAdapterResources,
    platform_build::environment::{
        prepare_command_environment_with_cargo_home, set_controlled_command_path, validated_scenario_directory,
    },
    process_boundary::validate_sealed_process_installation,
};
use crate::{CapabilityExecutionDecision, ClockControl, RandomnessControl, ScenarioAdapter};

mod action;
pub(super) mod outer_owner;
mod retained_build_env;
mod retained_cache;
mod retained_host_command;
mod retained_pkg_config;
mod retained_toolchain;
mod scope;
#[cfg(test)]
#[path = "../../tests/scenario/adapters/cargo_process/test_support/mod.rs"]
mod test_support;

pub(in crate::scenario) use action::CargoProcessAction;
use outer_owner::RetainedOuterProcessOwner;
use retained_build_env::RetainedBuildEnvironment;
use retained_cache::RetainedCargoInputs;
use retained_host_command::RetainedHostCommand;
use retained_pkg_config::RetainedPkgConfig;
pub(super) use retained_toolchain::RetainedRustToolchain;

const RESOURCE_NAME: &str = "cargo-process";
/// Host build tools that dependency build scripts run by name, each with the
/// variable that names it to them: rav1d's x86 assembly runs `nasm` and
/// acacia-acl's native source check runs `cmake`. They may live outside the
/// controlled PATH, so the first of each on the host PATH is retained and named
/// to the child by its variable. A host whose builds need none goes without.
const HOST_BUILD_TOOLS: [(&str, &str); 2] = [("nasm", "NASM"), ("cmake", "CMAKE")];
const SCENARIO_TARGET_DIRECTORY_NAME: &str = ".acacia-acceptance-cargo-target";
const RETAINED_CARGO_BYTE_LENGTH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_BYTE_LENGTH");
const RETAINED_CARGO_HOME: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_HOME");
const RETAINED_CARGO_PATH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_PATH");
const RETAINED_CARGO_SHA256: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_SHA256");
const RETAINED_CARGO_PROFILE_DEV_DEBUG: Option<&str> =
    option_env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_PROFILE_DEV_DEBUG");
const RETAINED_CARGO_TARGET_ROOT: Option<&str> = option_env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_TARGET_ROOT");
const RETAINED_RUSTC_BYTE_LENGTH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_RUSTC_BYTE_LENGTH");
const RETAINED_RUSTC_PATH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_RUSTC_PATH");
const RETAINED_RUSTC_SHA256: &str = env!("ACACIA_ACCEPTANCE_RETAINED_RUSTC_SHA256");

struct CargoProcessState {
    cargo_inputs: RetainedCargoInputs,
    outer_owner: RetainedOuterProcessOwner,
    pkg_config: RetainedPkgConfig,
    build_env: RetainedBuildEnvironment,
    host_tools: Vec<(&'static str, RetainedHostCommand)>,
    toolchain: RetainedRustToolchain,
    closed: bool,
}

impl CargoProcessState {
    fn validate(&self) -> Result<(), String> {
        self.cargo_inputs.validate_unchanged()?;
        self.outer_owner.validate_unchanged()?;
        self.pkg_config.validate_unchanged()?;
        for (_, tool) in &self.host_tools {
            tool.validate_unchanged()?;
        }
        self.toolchain.validate_unchanged()
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario cargo-process adapter was already closed".to_owned());
        }
        self.validate()?;
        self.cargo_inputs.close()?;
        self.closed = true;
        Ok(())
    }
}

pub struct CargoProcessAdapter {
    state: Rc<RefCell<CargoProcessState>>,
    filesystem_root: PathBuf,
    scenario_root: PathBuf,
}

impl fmt::Debug for CargoProcessAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, cargo_home, cargo_target, cargo_profile, cargo, rustc, pkg_config, host_tools) = self
            .state
            .try_borrow()
            .map_or((false, None, None, None, None, None, None, Vec::new()), |state| {
                (
                    !state.closed,
                    Some(state.cargo_inputs.home().to_path_buf()),
                    state.cargo_inputs.target_directory().map(Path::to_path_buf),
                    state.cargo_inputs.profile_dev_debug().map(str::to_owned),
                    Some(state.toolchain.cargo_path().to_path_buf()),
                    Some(state.toolchain.rustc_path().to_path_buf()),
                    Some(state.pkg_config.command_path().to_path_buf()),
                    state
                        .host_tools
                        .iter()
                        .map(|(variable, tool)| (*variable, tool.command_path().to_path_buf()))
                        .collect(),
                )
            });
        formatter
            .debug_struct("CargoProcessAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("scenario_root", &self.scenario_root)
            .field("open", &open)
            .field("cargo_home", &cargo_home)
            .field("cargo_target", &cargo_target)
            .field("cargo_profile_dev_debug", &cargo_profile)
            .field("cargo", &cargo)
            .field("rustc", &rustc)
            .field("pkg_config", &pkg_config)
            .field("host_tools", &host_tools)
            .finish()
    }
}

impl CargoProcessAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        let outer_owner = RetainedOuterProcessOwner::capture(RESOURCE_NAME)?;
        let pkg_config = RetainedPkgConfig::capture()?;
        let build_env = RetainedBuildEnvironment::capture();
        let host_tools = capture_host_build_tools(std::env::var_os("PATH").as_deref())?;
        let toolchain = RetainedRustToolchain::capture_expected(
            PathBuf::from(RETAINED_CARGO_PATH),
            PathBuf::from(RETAINED_RUSTC_PATH),
            RETAINED_CARGO_BYTE_LENGTH,
            RETAINED_CARGO_SHA256,
            RETAINED_RUSTC_BYTE_LENGTH,
            RETAINED_RUSTC_SHA256,
        )?;
        Self::install_with_outer_owner(
            clock,
            randomness,
            filesystem_root,
            scenario_root,
            decision,
            resources,
            PathBuf::from(RETAINED_CARGO_HOME),
            RETAINED_CARGO_TARGET_ROOT.map(PathBuf::from),
            RETAINED_CARGO_PROFILE_DEV_DEBUG.map(str::to_owned),
            pkg_config,
            build_env,
            host_tools,
            toolchain,
            outer_owner,
        )
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn install_retained(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
        cargo_home_path: PathBuf,
        cargo_target_root: Option<PathBuf>,
        cargo_profile_dev_debug: Option<String>,
        cargo_path: PathBuf,
        rustc_path: PathBuf,
        pkg_config_path: PathBuf,
        host_path: Option<&OsStr>,
    ) -> Result<Self, String> {
        let pkg_config = RetainedPkgConfig::capture_for_test(pkg_config_path)?;
        Self::install_retained_with_captured_build_env(
            clock,
            randomness,
            filesystem_root,
            scenario_root,
            decision,
            resources,
            cargo_home_path,
            cargo_target_root,
            cargo_profile_dev_debug,
            cargo_path,
            rustc_path,
            pkg_config,
            RetainedBuildEnvironment::default(),
            host_path,
        )
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn install_retained_with_captured_build_env(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
        cargo_home_path: PathBuf,
        cargo_target_root: Option<PathBuf>,
        cargo_profile_dev_debug: Option<String>,
        cargo_path: PathBuf,
        rustc_path: PathBuf,
        pkg_config: RetainedPkgConfig,
        build_env: RetainedBuildEnvironment,
        host_path: Option<&OsStr>,
    ) -> Result<Self, String> {
        let host_tools = capture_host_build_tools(host_path)?;
        let toolchain = RetainedRustToolchain::capture(cargo_path, rustc_path)?;
        Self::install_with_outer_owner(
            clock,
            randomness,
            filesystem_root,
            scenario_root,
            decision,
            resources,
            cargo_home_path,
            cargo_target_root,
            cargo_profile_dev_debug,
            pkg_config,
            build_env,
            host_tools,
            toolchain,
            RetainedOuterProcessOwner::for_test(RESOURCE_NAME),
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
        cargo_home_path: PathBuf,
        cargo_target_root: Option<PathBuf>,
        cargo_profile_dev_debug: Option<String>,
        pkg_config: RetainedPkgConfig,
        build_env: RetainedBuildEnvironment,
        host_tools: Vec<(&'static str, RetainedHostCommand)>,
        toolchain: RetainedRustToolchain,
        outer_owner: RetainedOuterProcessOwner,
    ) -> Result<Self, String> {
        validate_sealed_process_installation(
            RESOURCE_NAME,
            clock,
            randomness,
            filesystem_root,
            scenario_root,
            decision,
        )?;
        let cargo_inputs = RetainedCargoInputs::capture(
            cargo_home_path,
            scenario_root,
            cargo_target_root,
            cargo_profile_dev_debug,
        )?;
        outer_owner.validate_unchanged()?;
        pkg_config.validate_unchanged()?;
        for (_, tool) in &host_tools {
            tool.validate_unchanged()?;
        }
        toolchain.validate_unchanged()?;
        let state = Rc::new(RefCell::new(CargoProcessState {
            cargo_inputs,
            outer_owner,
            pkg_config,
            build_env,
            host_tools,
            toolchain,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state
                .try_borrow_mut()
                .map_err(|_| "scenario cargo-process toolchain is still borrowed during close".to_owned())?;
            state.close()
        })?;
        Ok(Self {
            state,
            filesystem_root: filesystem_root.to_owned(),
            scenario_root: scenario_root.to_owned(),
        })
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        InstalledAdapterReport::observed(
            ScenarioAdapter::CargoProcess,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub(in crate::scenario) fn prepare(&self, action: CargoProcessAction) -> Result<Command, String> {
        let (
            cargo_home,
            cargo_target,
            cargo_profile_dev_debug,
            cargo,
            rustc,
            mut command_directories,
            pkg_config,
            build_env,
            host_tools,
            outer_process_token,
        ) = {
            let state = self
                .state
                .try_borrow()
                .map_err(|_| "scenario cargo-process toolchain is mutably borrowed".to_owned())?;
            if state.closed {
                return Err("scenario cargo-process adapter is closed".to_owned());
            }
            state.validate()?;
            (
                state.cargo_inputs.home().to_path_buf(),
                state.cargo_inputs.target_directory().map(Path::to_path_buf),
                state.cargo_inputs.profile_dev_debug().map(str::to_owned),
                state.toolchain.cargo_path().to_path_buf(),
                state.toolchain.rustc_path().to_path_buf(),
                state.toolchain.command_directories()?,
                state.pkg_config.clone(),
                state.build_env.clone(),
                state.host_tools.clone(),
                state.outer_owner.token().map(OsStr::to_os_string),
            )
        };
        command_directories.push(pkg_config.command_directory().to_path_buf());
        let cargo_target = match cargo_target {
            Some(target) => target,
            None => validated_scenario_directory(
                &self.scenario_root.join(SCENARIO_TARGET_DIRECTORY_NAME),
                "Cargo process target directory",
            )?,
        };
        let mut command = Command::new(&cargo);
        prepare_command_environment_with_cargo_home(
            &mut command,
            &self.filesystem_root,
            &cargo_home,
            outer_process_token.as_deref(),
        )?;
        set_controlled_command_path(&mut command, &command_directories)?;
        pkg_config.configure(&mut command);
        build_env.configure(&mut command);
        for (variable, tool) in &host_tools {
            command.env(variable, tool.command_path());
        }
        command
            .env("CARGO", cargo)
            .env("RUSTC", rustc)
            .env("CARGO_TARGET_DIR", cargo_target);
        if let Some(debug) = cargo_profile_dev_debug {
            command.env("CARGO_PROFILE_DEV_DEBUG", debug);
        }
        action.configure(&mut command, &self.filesystem_root)?;
        Ok(command)
    }

    pub fn validate_executables(&self) -> Result<(), String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario cargo-process toolchain is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario cargo-process adapter is closed".to_owned());
        }
        state.validate()
    }
}

/// Retains the first of each [`HOST_BUILD_TOOLS`] command on `path`, paired
/// with the variable that names it to the child.
fn capture_host_build_tools(path: Option<&OsStr>) -> Result<Vec<(&'static str, RetainedHostCommand)>, String> {
    let Some(path) = path else {
        return Ok(Vec::new());
    };
    let mut tools = Vec::new();
    for (name, variable) in HOST_BUILD_TOOLS {
        if let Some(command) = RetainedHostCommand::find(name, path)? {
            tools.push((variable, RetainedHostCommand::capture(name, command)?));
        }
    }
    Ok(tools)
}

#[cfg(test)]
#[path = "../../tests/scenario/adapters/cargo_process/mod.rs"]
mod tests;

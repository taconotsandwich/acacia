use std::{
    cell::RefCell,
    ffi::OsStr,
    fmt,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
    platform_build::environment::{
        prepare_command_environment_with_cargo_home, set_controlled_command_path,
        validated_scenario_directory,
    },
    process_boundary::validate_sealed_process_installation,
};
use crate::{CapabilityExecutionDecision, ClockControl, RandomnessControl, ScenarioAdapter};

mod action;
pub(super) mod outer_owner;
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
use retained_cache::RetainedCargoInputs;
use retained_host_command::RetainedHostCommand;
use retained_pkg_config::RetainedPkgConfig;
pub(super) use retained_toolchain::RetainedRustToolchain;

const RESOURCE_NAME: &str = "cargo-process";
const NASM: &str = "nasm";
const SCENARIO_TARGET_DIRECTORY_NAME: &str = ".acacia-acceptance-cargo-target";
const RETAINED_CARGO_BYTE_LENGTH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_BYTE_LENGTH");
const RETAINED_CARGO_HOME: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_HOME");
const RETAINED_CARGO_PATH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_PATH");
const RETAINED_CARGO_SHA256: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_SHA256");
const RETAINED_CARGO_PROFILE_DEV_DEBUG: Option<&str> =
    option_env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_PROFILE_DEV_DEBUG");
const RETAINED_CARGO_TARGET_ROOT: Option<&str> =
    option_env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_TARGET_ROOT");
const RETAINED_RUSTC_BYTE_LENGTH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_RUSTC_BYTE_LENGTH");
const RETAINED_RUSTC_PATH: &str = env!("ACACIA_ACCEPTANCE_RETAINED_RUSTC_PATH");
const RETAINED_RUSTC_SHA256: &str = env!("ACACIA_ACCEPTANCE_RETAINED_RUSTC_SHA256");

struct CargoProcessState {
    cargo_inputs: RetainedCargoInputs,
    outer_owner: RetainedOuterProcessOwner,
    pkg_config: RetainedPkgConfig,
    nasm: Option<RetainedHostCommand>,
    toolchain: RetainedRustToolchain,
    closed: bool,
}

impl CargoProcessState {
    fn validate(&self) -> Result<(), String> {
        self.cargo_inputs.validate_unchanged()?;
        self.outer_owner.validate_unchanged()?;
        self.pkg_config.validate_unchanged()?;
        if let Some(nasm) = &self.nasm {
            nasm.validate_unchanged()?;
        }
        self.toolchain.validate_unchanged()
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario cargo-process adapter was already closed".to_owned());
        }
        self.validate()?;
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
        let (open, cargo_home, cargo_target, cargo_profile, cargo, rustc, pkg_config, nasm) = self
            .state
            .try_borrow()
            .map_or((false, None, None, None, None, None, None, None), |state| {
                (
                    !state.closed,
                    Some(state.cargo_inputs.home().to_path_buf()),
                    state.cargo_inputs.target_directory().map(Path::to_path_buf),
                    state.cargo_inputs.profile_dev_debug().map(str::to_owned),
                    Some(state.toolchain.cargo_path().to_path_buf()),
                    Some(state.toolchain.rustc_path().to_path_buf()),
                    Some(state.pkg_config.command_path().to_path_buf()),
                    state
                        .nasm
                        .as_ref()
                        .map(|nasm| nasm.command_path().to_path_buf()),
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
            .field("nasm", &nasm)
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
        let nasm = capture_host_nasm()?;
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
            nasm,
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
        nasm_path: Option<PathBuf>,
    ) -> Result<Self, String> {
        let pkg_config = RetainedPkgConfig::capture_for_test(pkg_config_path)?;
        let nasm = nasm_path
            .map(|path| RetainedHostCommand::capture(NASM, path))
            .transpose()?;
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
            nasm,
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
        nasm: Option<RetainedHostCommand>,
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
            cargo_target_root,
            cargo_profile_dev_debug,
        )?;
        outer_owner.validate_unchanged()?;
        pkg_config.validate_unchanged()?;
        if let Some(nasm) = &nasm {
            nasm.validate_unchanged()?;
        }
        toolchain.validate_unchanged()?;
        let state = Rc::new(RefCell::new(CargoProcessState {
            cargo_inputs,
            outer_owner,
            pkg_config,
            nasm,
            toolchain,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario cargo-process toolchain is still borrowed during close".to_owned()
            })?;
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

    pub(in crate::scenario) fn prepare(
        &self,
        action: CargoProcessAction,
    ) -> Result<Command, String> {
        let (
            cargo_home,
            cargo_target,
            cargo_profile_dev_debug,
            cargo,
            rustc,
            mut command_directories,
            pkg_config,
            nasm,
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
                state.nasm.clone(),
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
        if let Some(nasm) = &nasm {
            command.env("NASM", nasm.command_path());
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

/// rav1d's x86 assembly runs `nasm`, which may live outside the controlled
/// PATH, so a host `nasm` is retained when there is one and named by `NASM`.
/// Hosts that build no x86 assembly need none.
fn capture_host_nasm() -> Result<Option<RetainedHostCommand>, String> {
    let Some(path) = std::env::var_os("PATH") else {
        return Ok(None);
    };
    RetainedHostCommand::find(NASM, &path)?
        .map(|command| RetainedHostCommand::capture(NASM, command))
        .transpose()
}

#[cfg(test)]
#[path = "../../tests/scenario/adapters/cargo_process/mod.rs"]
mod tests;

use std::{
    cell::RefCell,
    fmt,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use super::{
    fixed_timestep_seconds, InstalledAdapterReport, InstalledClockControl,
    InstalledRandomnessControl, ScenarioAdapterResources,
};
use crate::executable_artifact::ExecutableFileIdentity;
use crate::scenario::reviewed_platform_build::PlatformBuildWorkerOwnership;
use crate::{
    contract::runner_capability, scenario::ScenarioScope, CapabilityExecutionDecision,
    CapabilityProbeLease, ClockControl, PlatformTarget, ScenarioAdapter, ScenarioCapability,
};

#[path = "platform_build/environment.rs"]
pub(in crate::scenario) mod environment;
#[path = "platform_build/target_device.rs"]
mod target_device;

#[cfg(test)]
use crate::TARGET_DEVICE_ID_ENV;
use environment::{prepare_command_environment, set_controlled_command_path};
use target_device::configuration_from_lease;
pub use target_device::TargetDeviceConfiguration;
#[cfg(test)]
use target_device::{
    TARGET_DEVICE_PROBE_ENV, TARGET_DEVICE_TARGET_ENV, TARGET_DEVICE_TIMESTEP_BITS_ENV,
};

const RESOURCE_NAME: &str = "platform-build";
pub(crate) const PLATFORM_TOOLCHAIN_PROBE_ENV: &str = "ACACIA_ACCEPTANCE_TOOLCHAIN_PROBE_ID";
pub(crate) const PLATFORM_EXECUTABLE_IDENTITY_ENV: &str =
    "ACACIA_ACCEPTANCE_TOOLCHAIN_EXECUTABLE_IDENTITY";
pub(crate) const PLATFORM_ANDROID_NDK_BIN_ENV: &str = "ACACIA_ACCEPTANCE_ANDROID_NDK_BIN";
pub(crate) const PLATFORM_WEB_RUST_LLD_ENV: &str = "ACACIA_ACCEPTANCE_WEB_RUST_LLD";

struct PlatformBuildState {
    target: PlatformTarget,
    clock: InstalledClockControl,
    functional_lease: Option<CapabilityProbeLease>,
    containment_lease: Option<CapabilityProbeLease>,
    worker_ownership: Option<PlatformBuildWorkerOwnership>,
}

impl PlatformBuildState {
    fn leases(&self) -> Result<(&CapabilityProbeLease, &CapabilityProbeLease), String> {
        let functional = self
            .functional_lease
            .as_ref()
            .ok_or_else(|| "scenario platform-build functional lease is closed".to_owned())?;
        let containment = self
            .containment_lease
            .as_ref()
            .ok_or_else(|| "scenario platform-build containment lease is closed".to_owned())?;
        Ok((functional, containment))
    }

    fn validate_retained_inputs(&self) -> Result<(), String> {
        let (functional, containment) = self.leases()?;
        containment.validate_complete_descendant_containment()?;
        match self.target {
            PlatformTarget::AndroidArm64 => functional
                .android_toolchain()?
                .validate_executables_unchanged(),
            PlatformTarget::WebWasm32 => {
                functional.web_toolchain()?.validate_executables_unchanged()
            }
            PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android => {
                let InstalledClockControl::FixedSeconds { seconds_bits } = self.clock else {
                    return Err(format!(
                        "platform-build target `{}` has no retained fixed timestep",
                        self.target
                    ));
                };
                configuration_from_lease(self.target, functional, seconds_bits).map(|_| ())
            }
        }
    }

    fn close(&mut self) -> Result<(), String> {
        match (
            self.functional_lease.is_some(),
            self.containment_lease.is_some(),
        ) {
            (false, false) => {
                return Err("scenario platform-build leases were already closed".to_owned());
            }
            (true, false) | (false, true) => {
                return Err("scenario platform-build lease state is inconsistent".to_owned());
            }
            (true, true) => {}
        }
        let mut failures = Vec::new();
        if let Err(error) = self.validate_retained_inputs() {
            failures.push(error);
        }
        if let Some(ownership) = self.worker_ownership.take() {
            if let Err(error) = ownership.validate_unchanged() {
                failures.push(error);
            }
        }
        drop((
            self.functional_lease
                .take()
                .expect("open platform-build state has a functional lease"),
            self.containment_lease
                .take()
                .expect("open platform-build state has a containment lease"),
        ));
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }
}

pub struct PlatformBuildAdapter {
    state: Rc<RefCell<PlatformBuildState>>,
    target: PlatformTarget,
    filesystem_root: PathBuf,
    clock: InstalledClockControl,
}

impl fmt::Debug for PlatformBuildAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let open = self.state.try_borrow().is_ok_and(|state| {
            state.functional_lease.is_some() && state.containment_lease.is_some()
        });
        formatter
            .debug_struct("PlatformBuildAdapter")
            .field("target", &self.target)
            .field("filesystem_root", &self.filesystem_root)
            .field("clock", &self.clock)
            .field("open", &open)
            .finish()
    }
}

impl PlatformBuildAdapter {
    pub(in crate::scenario) fn install(
        target: PlatformTarget,
        clock: ClockControl,
        decision: &CapabilityExecutionDecision,
        filesystem_root: &Path,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        if !filesystem_root.is_dir() {
            return Err(format!(
                "platform-build filesystem root {} is not an installed scenario directory",
                filesystem_root.display()
            ));
        }
        if !decision.qualifies_execution() {
            return Err(format!(
                "platform-build target `{target}` requires an available capability decision"
            ));
        }
        let installed_clock = installed_clock_for_target(target, clock)?;
        let required = required_capability(target);
        let (functional, containment) = select_platform_leases(target, decision, required)?;
        validate_lease_for_target(target, functional, installed_clock)?;
        containment.validate_complete_descendant_containment()?;

        let state = Rc::new(RefCell::new(PlatformBuildState {
            target,
            clock: installed_clock,
            functional_lease: Some((*functional).clone()),
            containment_lease: Some((*containment).clone()),
            worker_ownership: None,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario platform-build leases are still borrowed during close".to_owned()
            })?;
            state.close()
        })?;
        Ok(Self {
            state,
            target,
            filesystem_root: filesystem_root.to_path_buf(),
            clock: installed_clock,
        })
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        InstalledAdapterReport::observed(
            ScenarioAdapter::PlatformBuild,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            self.clock,
            InstalledRandomnessControl::None,
        )
    }

    #[must_use]
    pub const fn target(&self) -> PlatformTarget {
        self.target
    }

    pub fn probe_id(&self) -> Result<String, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario platform-build leases are mutably borrowed".to_owned())?;
        let (functional, _) = state.leases()?;
        Ok(functional.probe_id().to_owned())
    }

    pub fn configure_child(&self, command: &mut Command) -> Result<(), String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario platform-build leases are mutably borrowed".to_owned())?;
        let (functional, containment) = state.leases()?;
        containment.validate_complete_descendant_containment()?;
        let target_device = match self.target {
            PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android => {
                let configuration = configuration_from_lease(
                    self.target,
                    functional,
                    self.target_device_timestep_bits()?,
                )?;
                configuration.require_exact_runner(command)?;
                Some(configuration)
            }
            PlatformTarget::AndroidArm64 | PlatformTarget::WebWasm32 => None,
        };
        prepare_command_environment(command, &self.filesystem_root)?;
        match self.target {
            PlatformTarget::AndroidArm64 => {
                let owner = functional.android_toolchain()?;
                owner.validate_executables_unchanged()?;
                if !owner.target_libdir().is_absolute() {
                    return Err("retained Android Rust target libdir is not absolute".to_owned());
                }
                command
                    .env("ANDROID_HOME", owner.sdk_root())
                    .env("ANDROID_SDK_ROOT", owner.sdk_root())
                    .env("ANDROID_NDK_HOME", owner.ndk_root())
                    .env(PLATFORM_ANDROID_NDK_BIN_ENV, owner.ndk_bin())
                    .env("RUSTC", owner.rustc_path())
                    .env("CARGO", owner.cargo_path());
                command
                    .env(
                        "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER",
                        owner.target_clang_wrapper_path(),
                    )
                    .env(
                        "CC_aarch64_linux_android",
                        owner.target_clang_wrapper_path(),
                    )
                    .env(
                        "CXX_aarch64_linux_android",
                        owner.target_clangxx_wrapper_path(),
                    )
                    .env("AR_aarch64_linux_android", owner.llvm_ar_path());
                let cargo_directory = owner.cargo_path().parent().ok_or_else(|| {
                    "retained Android Cargo executable has no parent directory".to_owned()
                })?;
                set_controlled_command_path(
                    command,
                    &[owner.ndk_bin().to_path_buf(), cargo_directory.to_path_buf()],
                )?;
            }
            PlatformTarget::WebWasm32 => {
                let owner = functional.web_toolchain()?;
                owner.validate_executables_unchanged()?;
                if !owner.target_libdir().is_absolute() {
                    return Err("retained Web Rust target libdir is not absolute".to_owned());
                }
                command
                    .env("RUSTC", owner.rustc_path())
                    .env("CARGO", owner.cargo_path())
                    .env(PLATFORM_WEB_RUST_LLD_ENV, owner.rust_lld_path());
                let cargo_directory = owner.cargo_path().parent().ok_or_else(|| {
                    "retained Web Cargo executable has no parent directory".to_owned()
                })?;
                set_controlled_command_path(command, &[cargo_directory.to_path_buf()])?;
            }
            PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android => {
                target_device
                    .as_ref()
                    .expect("target-device configuration must be selected")
                    .apply_environment(command);
            }
        }
        if matches!(
            self.target,
            PlatformTarget::AndroidArm64 | PlatformTarget::WebWasm32
        ) {
            command
                .env(PLATFORM_TOOLCHAIN_PROBE_ENV, functional.probe_id())
                .env(
                    PLATFORM_EXECUTABLE_IDENTITY_ENV,
                    toolchain_executable_identity_token(self.target, functional)?,
                )
                .env("CARGO_BUILD_JOBS", "4");
        }
        let requirement = runner_capability(required_capability(self.target));
        command.env(requirement.environment_variable, requirement.required_value);
        Ok(())
    }

    pub fn target_device_configuration(&self) -> Result<TargetDeviceConfiguration, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario platform-build leases are mutably borrowed".to_owned())?;
        let (functional, containment) = state.leases()?;
        containment.validate_complete_descendant_containment()?;
        configuration_from_lease(self.target, functional, self.target_device_timestep_bits()?)
    }

    pub(crate) fn validate_retained_inputs(&self) -> Result<(), String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario platform-build leases are mutably borrowed".to_owned())?;
        state.validate_retained_inputs()
    }

    pub(in crate::scenario) fn install_worker_ownership(
        &self,
        ownership: PlatformBuildWorkerOwnership,
    ) -> Result<(), String> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario platform-build leases are already borrowed".to_owned())?;
        state.leases()?;
        if state.worker_ownership.is_some() {
            return Err("scenario platform-build worker was installed more than once".to_owned());
        }
        state.worker_ownership = Some(ownership);
        Ok(())
    }

    pub(in crate::scenario) fn validate_worker_ownership(&self) -> Result<(), String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario platform-build leases are mutably borrowed".to_owned())?;
        state
            .worker_ownership
            .as_ref()
            .ok_or_else(|| "scenario platform-build has no retained worker ownership".to_owned())?
            .validate_unchanged()
    }

    pub fn toolchain_executable_identity_token(&self) -> Result<String, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario platform-build leases are mutably borrowed".to_owned())?;
        let (functional, containment) = state.leases()?;
        containment.validate_complete_descendant_containment()?;
        toolchain_executable_identity_token(self.target, functional)
    }

    pub(crate) fn web_executable_identity_token(
        &self,
        wasm_bindgen: &ExecutableFileIdentity,
    ) -> Result<String, String> {
        if self.target != PlatformTarget::WebWasm32 {
            return Err("wasm-bindgen identity is valid only for a Web platform build".to_owned());
        }
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario platform-build leases are mutably borrowed".to_owned())?;
        let (functional, containment) = state.leases()?;
        containment.validate_complete_descendant_containment()?;
        functional
            .web_toolchain()?
            .executable_identity_token_with_wasm_bindgen(wasm_bindgen)
    }

    pub(crate) fn android_sdk_root(&self) -> Result<Option<PathBuf>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario platform-build leases are mutably borrowed".to_owned())?;
        let (functional, containment) = state.leases()?;
        containment.validate_complete_descendant_containment()?;
        match self.target {
            PlatformTarget::AndroidArm64 => Ok(Some(
                functional.android_toolchain()?.sdk_root().to_path_buf(),
            )),
            PlatformTarget::WebWasm32 => Ok(None),
            PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android => {
                Err(format!(
                    "platform-build toolchain adapter does not qualify target `{}`",
                    self.target
                ))
            }
        }
    }

    fn target_device_timestep_bits(&self) -> Result<u32, String> {
        match self.clock {
            InstalledClockControl::FixedSeconds { seconds_bits } => Ok(seconds_bits),
            actual => Err(format!(
                "platform-build target `{}` has no installed fixed target-device timestep; \
                 observed {actual:?}",
                self.target
            )),
        }
    }
}

fn installed_clock_for_target(
    target: PlatformTarget,
    clock: ClockControl,
) -> Result<InstalledClockControl, String> {
    match (target, clock) {
        (
            PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android,
            ClockControl::Fixed(timestep),
        ) => Ok(InstalledClockControl::FixedSeconds {
            seconds_bits: fixed_timestep_seconds(timestep)?.to_bits(),
        }),
        (
            PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android,
            ClockControl::None | ClockControl::Wall,
        ) => Err(format!(
            "platform-build target-device target `{target}` requires an exact fixed clock"
        )),
        (PlatformTarget::AndroidArm64 | PlatformTarget::WebWasm32, ClockControl::None) => {
            Ok(InstalledClockControl::None)
        }
        (
            PlatformTarget::AndroidArm64 | PlatformTarget::WebWasm32,
            ClockControl::Fixed(_) | ClockControl::Wall,
        ) => Err(format!(
            "platform-build artifact target `{target}` requires `@clock:none`"
        )),
    }
}

fn select_platform_leases(
    target: PlatformTarget,
    decision: &CapabilityExecutionDecision,
    required: ScenarioCapability,
) -> Result<(&CapabilityProbeLease, &CapabilityProbeLease), String> {
    let mut functional = None;
    let mut containment = None;
    for lease in decision.available_leases() {
        match lease.capability() {
            capability if capability == required => {
                if functional.replace(lease).is_some() {
                    return Err(format!(
                        "platform-build target `{target}` has duplicate `{}` leases",
                        required.as_str()
                    ));
                }
            }
            ScenarioCapability::CompleteDescendantContainment => {
                if containment.replace(lease).is_some() {
                    return Err(format!(
                        "platform-build target `{target}` has duplicate \
                         `complete-descendant-containment` leases"
                    ));
                }
            }
            unexpected => {
                return Err(format!(
                    "platform-build target `{target}` has unexpected `{}` lease",
                    unexpected.as_str()
                ));
            }
        }
    }
    let functional = functional.ok_or_else(|| {
        format!(
            "platform-build target `{target}` has no retained `{}` functional lease",
            required.as_str()
        )
    })?;
    let containment = containment.ok_or_else(|| {
        format!(
            "platform-build target `{target}` requires exactly one separate \
             `complete-descendant-containment` lease; observed 0"
        )
    })?;
    Ok((functional, containment))
}

const fn required_capability(target: PlatformTarget) -> ScenarioCapability {
    match target {
        PlatformTarget::AndroidArm64 => ScenarioCapability::AndroidToolchain,
        PlatformTarget::WebWasm32 => ScenarioCapability::WebToolchain,
        PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android => {
            ScenarioCapability::TargetDevice
        }
    }
}

fn validate_lease_for_target(
    target: PlatformTarget,
    lease: &CapabilityProbeLease,
    clock: InstalledClockControl,
) -> Result<(), String> {
    match target {
        PlatformTarget::AndroidArm64 => lease.android_toolchain().map(|_| ()),
        PlatformTarget::WebWasm32 => lease.web_toolchain().map(|_| ()),
        PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android => {
            let InstalledClockControl::FixedSeconds { seconds_bits } = clock else {
                return Err(format!(
                    "platform-build target `{target}` has no retained fixed timestep"
                ));
            };
            configuration_from_lease(target, lease, seconds_bits).map(|_| ())
        }
    }
}

fn toolchain_executable_identity_token(
    target: PlatformTarget,
    lease: &CapabilityProbeLease,
) -> Result<String, String> {
    match target {
        PlatformTarget::AndroidArm64 => lease.android_toolchain()?.executable_identity_token(),
        PlatformTarget::WebWasm32 => lease.web_toolchain()?.executable_identity_token(),
        PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android => Err(format!(
            "platform-build target `{target}` has no toolchain executable identity"
        )),
    }
}

impl ScenarioScope {
    pub fn install_platform_build(&mut self) -> Result<(), String> {
        let (declared, target, clock, decision) = {
            let plan = self
                .plan
                .as_ref()
                .ok_or_else(|| "platform-build installation requires a scenario plan".to_owned())?;
            let target = plan.metadata().platform_target.ok_or_else(|| {
                "platform-build installation requires an exact platform target".to_owned()
            })?;
            (
                plan.metadata().adapters.clone(),
                target,
                plan.metadata().clock,
                plan.capability_decision().clone(),
            )
        };
        if !declared.contains(&ScenarioAdapter::PlatformBuild) {
            return Err(self.installed_adapters.reject(
                "adapter `platform-build` was installed but is not declared by the reviewed \
                 scenario",
            ));
        }
        if self.platform_build.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `platform-build` was installed more than once"));
        }
        let Some((filesystem_root, _)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("platform-build installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_path_buf();
        let adapter = match PlatformBuildAdapter::install(
            target,
            clock,
            &decision,
            &filesystem_root,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `platform-build`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::PlatformBuild)?;
        self.platform_build = Some(adapter);
        Ok(())
    }

    pub fn platform_build(&self) -> Result<&PlatformBuildAdapter, String> {
        self.platform_build
            .as_ref()
            .ok_or_else(|| "platform-build adapter is not installed".to_owned())
    }
}

#[cfg(test)]
#[path = "../../tests/scenario/adapters/platform_build/mod.rs"]
mod tests;

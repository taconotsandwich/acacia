use std::{
    cell::RefCell,
    ffi::OsStr,
    fmt,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use super::{
    platform_build::environment::{
        prepare_command_environment_with_cargo_home, set_controlled_command_path,
        validated_scenario_directory,
    },
    process_boundary::validate_sealed_process_installation,
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{CapabilityExecutionDecision, ClockControl, RandomnessControl, ScenarioAdapter};

mod action;
pub(super) mod outer_owner;
mod retained_cache;
mod retained_toolchain;
mod scope;
#[cfg(test)]
mod test_support;

pub(in crate::scenario) use action::CargoProcessAction;
use outer_owner::RetainedOuterProcessOwner;
use retained_cache::RetainedCargoInputs;
use retained_toolchain::RetainedRustToolchain;

const RESOURCE_NAME: &str = "cargo-process";
const SCENARIO_TARGET_DIRECTORY_NAME: &str = ".acacia-acceptance-cargo-target";
const RETAINED_CARGO_BUILD_JOBS: &str = env!("ACACIA_ACCEPTANCE_RETAINED_CARGO_BUILD_JOBS");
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
    toolchain: RetainedRustToolchain,
    closed: bool,
}

impl CargoProcessState {
    fn validate(&self) -> Result<(), String> {
        self.cargo_inputs.validate_unchanged()?;
        self.outer_owner.validate_unchanged()?;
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
        let (open, cargo_home, cargo_target, cargo_build_jobs, cargo_profile, cargo, rustc) = self
            .state
            .try_borrow()
            .map_or((false, None, None, None, None, None, None), |state| {
                (
                    !state.closed,
                    Some(state.cargo_inputs.home().to_path_buf()),
                    state.cargo_inputs.target_directory().map(Path::to_path_buf),
                    Some(state.cargo_inputs.build_jobs().to_owned()),
                    state.cargo_inputs.profile_dev_debug().map(str::to_owned),
                    Some(state.toolchain.cargo_path().to_path_buf()),
                    Some(state.toolchain.rustc_path().to_path_buf()),
                )
            });
        formatter
            .debug_struct("CargoProcessAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("scenario_root", &self.scenario_root)
            .field("open", &open)
            .field("cargo_home", &cargo_home)
            .field("cargo_target", &cargo_target)
            .field("cargo_build_jobs", &cargo_build_jobs)
            .field("cargo_profile_dev_debug", &cargo_profile)
            .field("cargo", &cargo)
            .field("rustc", &rustc)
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
            RETAINED_CARGO_BUILD_JOBS.to_owned(),
            RETAINED_CARGO_PROFILE_DEV_DEBUG.map(str::to_owned),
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
        cargo_build_jobs: String,
        cargo_profile_dev_debug: Option<String>,
        cargo_path: PathBuf,
        rustc_path: PathBuf,
    ) -> Result<Self, String> {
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
            cargo_build_jobs,
            cargo_profile_dev_debug,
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
        cargo_build_jobs: String,
        cargo_profile_dev_debug: Option<String>,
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
            cargo_build_jobs,
            cargo_profile_dev_debug,
        )?;
        outer_owner.validate_unchanged()?;
        toolchain.validate_unchanged()?;
        let state = Rc::new(RefCell::new(CargoProcessState {
            cargo_inputs,
            outer_owner,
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
            cargo_build_jobs,
            cargo_profile_dev_debug,
            cargo,
            rustc,
            command_directories,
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
                state.cargo_inputs.build_jobs().to_owned(),
                state.cargo_inputs.profile_dev_debug().map(str::to_owned),
                state.toolchain.cargo_path().to_path_buf(),
                state.toolchain.rustc_path().to_path_buf(),
                state.toolchain.command_directories()?,
                state.outer_owner.token().map(OsStr::to_os_string),
            )
        };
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
        command
            .env("CARGO", cargo)
            .env("RUSTC", rustc)
            .env("CARGO_TARGET_DIR", cargo_target)
            .env("CARGO_BUILD_JOBS", cargo_build_jobs);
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

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, fs};

    use super::test_support::*;
    use super::*;
    use crate::{
        contract::runner_capability, CapabilityPreflightOutcome, CapabilityProbeLease,
        ScenarioCapability,
    };
    #[test]
    fn actions_own_exact_cargo_arguments() {
        let fixture = TestRoot::new();
        let decision = capability_free_decision();
        let mut resources = ScenarioAdapterResources::default();
        let adapter = install(&fixture, &decision, &mut resources);
        let cases = [
            (
                CargoProcessAction::ResolveReviewedLock,
                &["metadata", "--format-version=1", "--offline"][..],
            ),
            (
                CargoProcessAction::Metadata,
                &["metadata", "--format-version=1", "--offline", "--frozen"][..],
            ),
            (
                CargoProcessAction::Build,
                &["build", "--quiet", "--offline", "--frozen"][..],
            ),
            (
                CargoProcessAction::RunReviewedProbe,
                &["run", "--quiet", "--offline", "--frozen"][..],
            ),
        ];
        for (action, expected_prefix) in cases {
            let command = adapter.prepare(action).unwrap();
            let mut expected = expected_prefix
                .iter()
                .map(OsString::from)
                .collect::<Vec<_>>();
            expected.push(OsString::from("--manifest-path"));
            expected.push(fixture.workspace_root.join("Cargo.toml").into_os_string());
            assert_eq!(command_args(&command), expected);
        }
        assert!(resources.close_all().failures.is_empty());
    }

    #[test]
    fn command_uses_explicit_retained_caches_and_scenario_owned_environment() {
        let fixture = TestRoot::new();
        let decision = capability_free_decision();
        let mut resources = ScenarioAdapterResources::default();
        let adapter = install(&fixture, &decision, &mut resources);

        let command = adapter.prepare(CargoProcessAction::Build).unwrap();
        let expected_target = fixture
            .cargo_target_root
            .join(retained_cache::TARGET_DIRECTORY_NAME);

        assert_eq!(command.get_program(), fixture.cargo);
        assert_eq!(
            command.get_current_dir(),
            Some(fixture.workspace_root.as_path())
        );
        assert_eq!(
            command_env(&command, "CARGO"),
            Some(fixture.cargo.as_os_str())
        );
        assert_eq!(
            command_env(&command, "CARGO_HOME"),
            Some(fixture.cargo_home.as_os_str())
        );
        assert_eq!(
            command_env(&command, "CARGO_BUILD_JOBS"),
            Some(OsStr::new("32"))
        );
        assert_eq!(
            command_env(&command, "CARGO_PROFILE_DEV_DEBUG"),
            Some(OsStr::new("0"))
        );
        assert_eq!(
            command_env(&command, "RUSTC"),
            Some(fixture.rustc.as_os_str())
        );
        assert_eq!(
            command_env(&command, "CARGO_TARGET_DIR"),
            Some(expected_target.as_os_str())
        );
        assert!(!expected_target.starts_with(&fixture.scenario_root));
        assert_eq!(
            adapter.installation().adapter(),
            ScenarioAdapter::CargoProcess
        );
        assert_eq!(
            adapter.installation().filesystem_root(),
            fixture.workspace_root
        );
        assert!(adapter.validate_executables().is_ok());

        let close = resources.close_all();
        assert!(close.failures.is_empty(), "{:?}", close.failures);
        assert!(resources.all_closed());
        assert!(adapter
            .prepare(CargoProcessAction::Metadata)
            .unwrap_err()
            .contains("closed"));
    }

    #[test]
    fn command_falls_back_to_a_scenario_target_without_runner_cache() {
        let fixture = TestRoot::new();
        let decision = capability_free_decision();
        let mut resources = ScenarioAdapterResources::default();
        let adapter = CargoProcessAdapter::install_retained(
            ClockControl::None,
            RandomnessControl::None,
            &fixture.workspace_root,
            &fixture.scenario_root,
            &decision,
            &mut resources,
            fixture.cargo_home.clone(),
            None,
            "8".to_owned(),
            None,
            fixture.cargo.clone(),
            fixture.rustc.clone(),
        )
        .unwrap();

        let command = adapter.prepare(CargoProcessAction::Metadata).unwrap();
        let expected_target = fixture.scenario_root.join(SCENARIO_TARGET_DIRECTORY_NAME);
        assert_eq!(
            command_env(&command, "CARGO_TARGET_DIR"),
            Some(expected_target.as_os_str())
        );
        assert_eq!(command_env(&command, "CARGO_PROFILE_DEV_DEBUG"), None);

        let close = resources.close_all();
        assert!(close.failures.is_empty(), "{:?}", close.failures);
    }

    #[test]
    fn retained_inputs_and_fixture_configuration_are_revalidated() {
        let fixture = TestRoot::new();
        let decision = capability_free_decision();
        let mut resources = ScenarioAdapterResources::default();
        let adapter = install(&fixture, &decision, &mut resources);

        fs::write(&fixture.rustc, b"mutated retained rustc").unwrap();

        let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
        assert!(error.contains("retained Rust compiler"), "{error}");
        let failed_close = resources.close_all();
        assert_eq!(failed_close.failures.len(), 1);
        assert!(!resources.all_closed());

        fs::write(&fixture.rustc, b"retained rustc").unwrap();
        fs::write(fixture.cargo_home.join("config.toml"), b"[net]").unwrap();
        let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
        assert!(error.contains("ambient Cargo configuration"), "{error}");
        let failed_close = resources.close_all();
        assert_eq!(failed_close.failures.len(), 1);
        fs::remove_file(fixture.cargo_home.join("config.toml")).unwrap();

        for file_name in ["credentials", "credentials.toml"] {
            let credentials = fixture.cargo_home.join(file_name);
            fs::write(&credentials, b"[registry]\ntoken = \"secret\"\n").unwrap();
            let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
            assert!(error.contains("ambient Cargo credentials"), "{error}");
            let failed_close = resources.close_all();
            assert_eq!(failed_close.failures.len(), 1);
            fs::remove_file(credentials).unwrap();
        }

        let fixture_config = fixture.scenario_root.join(".cargo");
        fs::create_dir(&fixture_config).unwrap();
        fs::write(fixture_config.join("config.toml"), b"[source]").unwrap();
        let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
        assert!(error.contains("fixture ancestor"), "{error}");
        fs::remove_dir_all(&fixture_config).unwrap();

        let close = resources.close_all();
        assert!(close.failures.is_empty(), "{:?}", close.failures);
        assert!(resources.all_closed());
    }

    #[test]
    fn installation_rejects_uncontrolled_inputs_and_unowned_workspace() {
        let fixture = TestRoot::new();
        let decision = capability_free_decision();
        let mut resources = ScenarioAdapterResources::default();
        let lease =
            CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
                Some(crate::ProcessContainmentGuarantee::CompleteDescendantTree)
            });
        let decision_with_lease = CapabilityExecutionDecision::for_test(
            decision.execution_id().clone(),
            vec![CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                probe: lease,
            }],
        );
        let unexpected_lease = validate_sealed_process_installation(
            RESOURCE_NAME,
            ClockControl::None,
            RandomnessControl::None,
            &fixture.workspace_root,
            &fixture.scenario_root,
            &decision_with_lease,
        )
        .unwrap_err();
        assert!(unexpected_lease.contains("exactly zero capability leases"));

        let invalid_jobs = CargoProcessAdapter::install_retained(
            ClockControl::None,
            RandomnessControl::None,
            &fixture.workspace_root,
            &fixture.scenario_root,
            &decision,
            &mut resources,
            fixture.cargo_home.clone(),
            Some(fixture.cargo_target_root.clone()),
            "0".to_owned(),
            Some("0".to_owned()),
            fixture.cargo.clone(),
            fixture.rustc.clone(),
        )
        .unwrap_err();
        assert!(invalid_jobs.contains("must be positive"), "{invalid_jobs}");

        let unexpected_tool = retained_toolchain::RetainedRustToolchain::capture_expected(
            fixture.cargo.clone(),
            fixture.rustc.clone(),
            "1",
            &"0".repeat(64),
            "1",
            &"0".repeat(64),
        )
        .unwrap_err();
        assert!(
            unexpected_tool.contains("does not match its build-time identity"),
            "{unexpected_tool}"
        );

        fs::write(fixture.cargo_home.join("config"), b"[build]").unwrap();
        let configured_home = CargoProcessAdapter::install_retained(
            ClockControl::None,
            RandomnessControl::None,
            &fixture.workspace_root,
            &fixture.scenario_root,
            &decision,
            &mut resources,
            fixture.cargo_home.clone(),
            Some(fixture.cargo_target_root.clone()),
            "32".to_owned(),
            Some("0".to_owned()),
            fixture.cargo.clone(),
            fixture.rustc.clone(),
        )
        .unwrap_err();
        assert!(
            configured_home.contains("ambient Cargo configuration"),
            "{configured_home}"
        );
        fs::remove_file(fixture.cargo_home.join("config")).unwrap();

        assert_credential_files_rejected(&fixture, &decision, &mut resources);

        let wall_clock = CargoProcessAdapter::install_retained(
            ClockControl::Wall,
            RandomnessControl::None,
            &fixture.workspace_root,
            &fixture.scenario_root,
            &decision,
            &mut resources,
            fixture.cargo_home.clone(),
            Some(fixture.cargo_target_root.clone()),
            "32".to_owned(),
            Some("0".to_owned()),
            fixture.cargo.clone(),
            fixture.rustc.clone(),
        )
        .unwrap_err();
        assert!(wall_clock.contains("no clock consumer"), "{wall_clock}");

        let outside = fixture.root.join("outside");
        fs::create_dir(&outside).unwrap();
        let unowned = CargoProcessAdapter::install_retained(
            ClockControl::None,
            RandomnessControl::None,
            &outside,
            &fixture.scenario_root,
            &decision,
            &mut resources,
            fixture.cargo_home.clone(),
            Some(fixture.cargo_target_root.clone()),
            "32".to_owned(),
            Some("0".to_owned()),
            fixture.cargo.clone(),
            fixture.rustc.clone(),
        )
        .unwrap_err();
        assert!(unowned.contains("does not own workspace root"), "{unowned}");
        assert!(resources.all_closed());
    }
}

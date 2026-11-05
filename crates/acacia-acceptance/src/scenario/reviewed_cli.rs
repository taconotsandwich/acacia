use acacia_process_supervisor::{BoundedPipeCapture, display_output};
use std::{
    collections::BTreeSet,
    process::{Command, Stdio},
    time::Duration,
};

use crate::{
    AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, ObservationId, ObservationUnit,
    ObservationValue, ObservedObservation, ScenarioScope,
};

mod invalid_build;
mod package;
pub(in crate::scenario) mod package_model;

#[allow(dead_code)]
#[path = "reviewed_cli/support/artifact.rs"]
pub(in crate::scenario) mod artifact;
#[allow(dead_code, unused_imports)]
#[path = "reviewed_cli/support/git_process.rs"]
pub(in crate::scenario) mod git_process;
#[allow(dead_code)]
#[path = "reviewed_cli/support/inventory.rs"]
pub(in crate::scenario) mod inventory;
#[allow(dead_code)]
#[path = "reviewed_cli/support/local_registry.rs"]
pub(in crate::scenario) mod local_registry;
#[allow(dead_code)]
#[path = "reviewed_cli/support/package_cache_oracle.rs"]
pub(in crate::scenario) mod package_cache_oracle;
#[allow(dead_code)]
#[path = "reviewed_cli/support/package_checkout_oracle.rs"]
pub(in crate::scenario) mod package_checkout_oracle;
#[allow(dead_code)]
#[path = "reviewed_cli/support/package_cli_checkout.rs"]
pub(in crate::scenario) mod package_cli_checkout;
#[allow(dead_code)]
#[path = "reviewed_cli/support/package_cli_environment.rs"]
pub(in crate::scenario) mod package_cli_environment;
#[allow(dead_code)]
#[path = "reviewed_cli/support/package_cli_registry.rs"]
pub(in crate::scenario) mod package_cli_registry;
#[allow(dead_code)]
#[path = "reviewed_cli/support/package_oracle.rs"]
pub(in crate::scenario) mod package_oracle;

mod packages {
    pub(super) use super::ResolvedProjection;
}

use super::process_observation::{drain_worker_processes, wait_for_worker_exit};

const CLI_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::scenario) struct ResolvedProjection {
    pub(in crate::scenario) name: String,
    pub(in crate::scenario) version: String,
    pub(in crate::scenario) commit: String,
    pub(in crate::scenario) source: String,
    pub(in crate::scenario) dependencies: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReviewedCliScenario {
    InvalidBuild,
    InvalidHostBuild,
    PackageDiamond,
    PackageCycle,
}

impl ReviewedCliScenario {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "build-invalid-request-001" => Ok(Self::InvalidBuild),
            "build-host-invalid-request-001" => Ok(Self::InvalidHostBuild),
            "package-diamond-resolution-001" => Ok(Self::PackageDiamond),
            "package-cycle-rejection-001" => Ok(Self::PackageCycle),
            other => Err(format!(
                "reviewed CLI binding does not own scenario `{other}`"
            )),
        }
    }

    const fn fixture_name(self) -> &'static str {
        match self {
            Self::InvalidBuild | Self::InvalidHostBuild => "c11_platform_build",
            Self::PackageDiamond | Self::PackageCycle => "c11_package_registry",
        }
    }

    const fn package_case(self) -> Option<package::PackageCase> {
        match self {
            Self::InvalidBuild | Self::InvalidHostBuild => None,
            Self::PackageDiamond => Some(package::PackageCase::Diamond),
            Self::PackageCycle => Some(package::PackageCase::Cycle),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedCliAssertion {
    InvalidInventories,
    InvalidPublication,
    DiamondSharedRelease,
    DiamondGraph,
    DiamondStorage,
    CycleError,
    CyclePublication,
    CycleInventories,
}

#[derive(Debug)]
enum ReviewedCliObservation {
    InvalidBuild(invalid_build::InvalidBuildObservation),
    Package(package::PackageObservation),
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedCliDriver {
    scenario: Option<ReviewedCliScenario>,
    package_preparation: Option<package::PackagePreparation>,
    observation: Option<ReviewedCliObservation>,
    recorded: BTreeSet<String>,
}

#[derive(Debug)]
pub(in crate::scenario) struct CliOutput {
    pub(in crate::scenario) exit_code: Option<i32>,
    pub(in crate::scenario) stdout: DecodedOutput,
    pub(in crate::scenario) stderr: DecodedOutput,
}

#[derive(Debug)]
pub(in crate::scenario) struct DecodedOutput {
    pub(in crate::scenario) text: String,
    pub(in crate::scenario) valid_utf8: bool,
}

impl DecodedOutput {
    fn from_bytes(bytes: Vec<u8>) -> Self {
        match String::from_utf8(bytes) {
            Ok(text) => Self {
                text,
                valid_utf8: true,
            },
            Err(error) => Self {
                text: format!("<non-UTF-8 output: {}>", display_output(error.as_bytes())),
                valid_utf8: false,
            },
        }
    }
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_cli(&mut self) -> Result<(), String> {
        if self.reviewed_cli.scenario.is_some() {
            return Err("reviewed CLI Given executed more than once".to_owned());
        }
        let scenario = ReviewedCliScenario::parse(self.scope.plan().scenario_id().as_str())?;
        let identity = self
            .scope
            .fixture_identity(FixtureSourceKind::Local, scenario.fixture_name())?
            .clone();
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        if scenario == ReviewedCliScenario::InvalidHostBuild {
            invalid_build::prepare_host_profiles(&self.scope)?;
        }
        self.reviewed_cli.package_preparation = scenario
            .package_case()
            .map(|case| package::prepare(&self.scope, case))
            .transpose()?;
        self.reviewed_cli.scenario = Some(scenario);
        Ok(())
    }

    pub fn execute_reviewed_invalid_build(
        &mut self,
        target: &str,
        profile: &str,
    ) -> Result<(), String> {
        self.require_reviewed_cli_execution(ReviewedCliScenario::InvalidBuild)?;
        let observation = invalid_build::execute(&mut self.scope, target, profile)?;
        self.reviewed_cli.observation = Some(ReviewedCliObservation::InvalidBuild(observation));
        Ok(())
    }

    pub fn execute_reviewed_invalid_host_build(
        &mut self,
        flags: &str,
        manifest_tweak: &str,
    ) -> Result<(), String> {
        self.require_reviewed_cli_execution(ReviewedCliScenario::InvalidHostBuild)?;
        let observation = invalid_build::execute_host(&mut self.scope, flags, manifest_tweak)?;
        self.reviewed_cli.observation = Some(ReviewedCliObservation::InvalidBuild(observation));
        Ok(())
    }

    pub fn execute_reviewed_package(&mut self) -> Result<(), String> {
        let scenario = self
            .reviewed_cli
            .scenario
            .ok_or_else(|| "reviewed package When ran before Given".to_owned())?;
        let case = scenario.package_case().ok_or_else(|| {
            "reviewed package When was used for the invalid-build scenario".to_owned()
        })?;
        if self.reviewed_cli.observation.is_some() {
            return Err("reviewed CLI When executed more than once".to_owned());
        }
        let preparation = self
            .reviewed_cli
            .package_preparation
            .as_mut()
            .ok_or_else(|| "reviewed package preparation is absent".to_owned())?;
        let observation = package::execute(&mut self.scope, case, preparation)?;
        self.reviewed_cli.observation = Some(ReviewedCliObservation::Package(observation));
        Ok(())
    }

    pub fn record_reviewed_build_rejection(
        &mut self,
        declared_class: &str,
        declared_message: &str,
    ) -> Result<(), String> {
        let observation = match self.reviewed_cli.observation.as_ref() {
            Some(ReviewedCliObservation::InvalidBuild(observation)) => observation,
            Some(ReviewedCliObservation::Package(_)) => {
                return Err("invalid-build Then observed a package result".to_owned());
            }
            None => return Err("invalid-build Then ran before When".to_owned()),
        };
        let value = observation.rejection_value(declared_class, declared_message)?;
        self.record_reviewed_cli_observations(vec![(
            "build.error",
            ObservationUnit::Unitless,
            value,
        )])
    }

    pub fn record_reviewed_host_rejection(&mut self, declared_message: &str) -> Result<(), String> {
        let observation = match self.reviewed_cli.observation.as_ref() {
            Some(ReviewedCliObservation::InvalidBuild(observation)) => observation,
            Some(ReviewedCliObservation::Package(_)) => {
                return Err("invalid host-build Then observed a package result".to_owned());
            }
            None => return Err("invalid host-build Then ran before When".to_owned()),
        };
        let value = observation.host_rejection_value(declared_message)?;
        self.record_reviewed_cli_observations(vec![(
            "build.error",
            ObservationUnit::Unitless,
            value,
        )])
    }

    pub fn record_reviewed_cli(&mut self, assertion: ReviewedCliAssertion) -> Result<(), String> {
        let observations = match (&self.reviewed_cli.observation, assertion) {
            (
                Some(ReviewedCliObservation::InvalidBuild(observation)),
                ReviewedCliAssertion::InvalidInventories,
            ) => observation.inventory_observations(),
            (
                Some(ReviewedCliObservation::InvalidBuild(observation)),
                ReviewedCliAssertion::InvalidPublication,
            ) => observation.publication_observations(),
            (
                Some(ReviewedCliObservation::Package(observation)),
                ReviewedCliAssertion::DiamondSharedRelease,
            ) => observation.diamond_shared_release_observation()?,
            (
                Some(ReviewedCliObservation::Package(observation)),
                ReviewedCliAssertion::DiamondGraph,
            ) => observation.diamond_graph_observations()?,
            (
                Some(ReviewedCliObservation::Package(observation)),
                ReviewedCliAssertion::DiamondStorage,
            ) => observation.diamond_storage_observations()?,
            (
                Some(ReviewedCliObservation::Package(observation)),
                ReviewedCliAssertion::CycleError,
            ) => observation.cycle_error_observation()?,
            (
                Some(ReviewedCliObservation::Package(observation)),
                ReviewedCliAssertion::CyclePublication,
            ) => observation.cycle_publication_observations()?,
            (
                Some(ReviewedCliObservation::Package(observation)),
                ReviewedCliAssertion::CycleInventories,
            ) => observation.cycle_inventory_observations()?,
            (None, _) => return Err("reviewed CLI Then ran before When".to_owned()),
            _ => {
                return Err(format!(
                    "reviewed CLI assertion {assertion:?} does not belong to the active result"
                ));
            }
        };
        self.record_reviewed_cli_observations(observations)
    }

    fn require_reviewed_cli_execution(&self, expected: ReviewedCliScenario) -> Result<(), String> {
        let observed = self
            .reviewed_cli
            .scenario
            .ok_or_else(|| "reviewed CLI When ran before Given".to_owned())?;
        if observed != expected {
            return Err(format!(
                "reviewed CLI When expected {expected:?}, observed {observed:?}"
            ));
        }
        if self.reviewed_cli.observation.is_some() {
            return Err("reviewed CLI When executed more than once".to_owned());
        }
        Ok(())
    }

    fn record_reviewed_cli_observations(
        &mut self,
        observations: Vec<(&'static str, ObservationUnit, ObservationValue)>,
    ) -> Result<(), String> {
        for (id, unit, value) in observations {
            if !self.reviewed_cli.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed CLI observation `{id}` was recorded more than once"
                ));
            }
            self.scope.record_observation(ObservedObservation::new(
                ObservationId::parse(id).map_err(|error| error.to_string())?,
                unit,
                value,
            ))?;
        }
        Ok(())
    }
}

pub(in crate::scenario) fn run_cli(
    scope: &mut ScenarioScope,
    process_name: &str,
    description: &str,
    command: Command,
) -> Result<CliOutput, String> {
    let output = run_observed_process(scope, process_name, description, command, CLI_TIMEOUT)?;
    scope.cli_process()?.validate_executable()?;
    Ok(output)
}

pub(in crate::scenario) fn run_cli_with_timeout(
    scope: &mut ScenarioScope,
    process_name: &str,
    description: &str,
    command: Command,
    timeout: Duration,
) -> Result<CliOutput, String> {
    let output = run_observed_process(scope, process_name, description, command, timeout)?;
    scope.cli_process()?.validate_executable()?;
    Ok(output)
}

pub(in crate::scenario) fn run_observed_process(
    scope: &mut ScenarioScope,
    process_name: &str,
    description: &str,
    mut command: Command,
    timeout: Duration,
) -> Result<CliOutput, String> {
    command.stdin(Stdio::null());
    BoundedPipeCapture::configure(&mut command);
    let process = scope.processes_mut().spawn(process_name, &mut command)?;
    let stdout = scope
        .processes_mut()
        .take_stdout(process)?
        .ok_or_else(|| format!("{description} stdout pipe was not available"))?;
    let stderr = scope
        .processes_mut()
        .take_stderr(process)?
        .ok_or_else(|| format!("{description} stderr pipe was not available"))?;
    let mut capture = BoundedPipeCapture::from_pipes(stdout, stderr, description)?;
    let wait = wait_for_worker_exit(
        scope.processes_mut(),
        process,
        &mut capture,
        description,
        timeout,
    );
    let output = capture.finish(description);
    let mut failures = output.issues;
    if let Err(error) = &wait {
        failures.push(error.clone());
    }
    if !failures.is_empty() {
        if let Err(error) = drain_worker_processes(scope.processes_mut()) {
            failures.push(error);
        }
        return Err(format!(
            "{}; stdout: {}; stderr: {}",
            failures.join("; "),
            display_output(&output.stdout),
            display_output(&output.stderr)
        ));
    }
    let status = wait.expect("successful CLI wait retains its exit status");
    Ok(CliOutput {
        exit_code: status.code(),
        stdout: DecodedOutput::from_bytes(output.stdout),
        stderr: DecodedOutput::from_bytes(output.stderr),
    })
}

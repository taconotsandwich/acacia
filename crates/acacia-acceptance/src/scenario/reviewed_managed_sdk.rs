mod fixture;
mod negative_control;
mod process;

use std::collections::BTreeSet;

use crate::{
    AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, ObservationId, ObservationUnit,
    ObservationValue, ObservedObservation,
};

use fixture::{ArchiveMutation, DotnetInvocation, ManagedSdkFixture, SDK_VERSION};
use process::ManagedSdkExecution;

const FIXTURE_NAME: &str = "managed_sdk";
const PACKAGE_PIN_PROJECTION: &str =
    "the C# package global.json selects SDK 10.0.403 with rollForward disable and stable-only resolution";
const RUST_PIN_PROJECTION: &str = "the Rust-only project has no global.json SDK pin";
const REJECTION_PROJECTION: &str =
    "the reviewed untrusted SDK input is rejected by its typed provisioner boundary";
const EXECUTABLE_PROJECTION: &str =
    "both managed builds invoke the same canonical executable in the published SDK root";
const DOTNET_ROOT_PROJECTION: &str =
    "both managed builds set DOTNET_ROOT to the canonical published SDK root";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReviewedManagedSdkScenario {
    PackagePin,
    Provision,
    Rejection,
    RustInert,
}

impl ReviewedManagedSdkScenario {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "managed-sdk-project-pin-001" => Ok(Self::PackagePin),
            "managed-sdk-provision-001" => Ok(Self::Provision),
            "managed-sdk-rejection-001" => Ok(Self::Rejection),
            "managed-sdk-rust-inert-001" => Ok(Self::RustInert),
            other => Err(format!(
                "reviewed managed SDK binding does not own scenario `{other}`"
            )),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReviewedManagedSdkAssertion {
    PackagePin,
    DistributionRequests(u64),
    PublishedInstallations(u64),
    ArchiveRequestedOnce,
    CanonicalExecutable,
    ExactDotnetRoot,
    PoisonInvocations(u64),
    Rejection(String),
    EscapeEntries(u64),
    PartialStagingArtifacts(u64),
    RustNoPin,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedManagedSdkDriver {
    scenario: Option<ReviewedManagedSdkScenario>,
    fixture: Option<ManagedSdkFixture>,
    execution: Option<ManagedSdkExecution>,
    first_build: Option<crate::scenario::reviewed_cli::CliOutput>,
    mutation: Option<ArchiveMutation>,
    poison_path: bool,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_managed_sdk(&mut self) -> Result<(), String> {
        if self.reviewed_managed_sdk.scenario.is_some() {
            return Err("reviewed managed SDK Background executed more than once".to_owned());
        }
        let scenario = ReviewedManagedSdkScenario::parse(self.scope.plan().scenario_id().as_str())?;
        let identity = self
            .scope
            .fixture_identity(FixtureSourceKind::Local, FIXTURE_NAME)?
            .clone();
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        self.reviewed_managed_sdk.fixture = Some(ManagedSdkFixture::new(&self.scope)?);
        self.reviewed_managed_sdk.scenario = Some(scenario);
        Ok(())
    }

    pub fn require_empty_managed_sdk_cache(&self) -> Result<(), String> {
        self.managed_sdk_fixture()?.require_empty_cache()
    }

    pub fn enable_managed_sdk_poison_path(&mut self) -> Result<(), String> {
        self.require_managed_sdk_scenario()?;
        if self.reviewed_managed_sdk.poison_path {
            return Err("managed SDK poison PATH was enabled more than once".to_owned());
        }
        self.reviewed_managed_sdk.poison_path = true;
        Ok(())
    }

    pub fn configure_reviewed_managed_sdk_archive(&mut self, value: &str) -> Result<(), String> {
        self.require_managed_sdk_scenario()?;
        let mutation = ArchiveMutation::parse(value)?;
        self.start_managed_sdk_distribution(mutation)?;
        self.reviewed_managed_sdk.mutation = Some(mutation);
        Ok(())
    }

    pub fn configure_valid_managed_sdk_archive(&mut self, version: &str) -> Result<(), String> {
        if version != SDK_VERSION {
            return Err(format!(
                "reviewed SDK version `{version}` differs from `{SDK_VERSION}`"
            ));
        }
        self.start_managed_sdk_distribution(ArchiveMutation::Valid)
    }

    pub fn make_managed_sdk_distribution_unavailable(&mut self) -> Result<(), String> {
        if !self.managed_sdk_fixture()?.has_distribution() {
            self.start_managed_sdk_distribution(ArchiveMutation::Valid)?;
        }
        self.managed_sdk_fixture()?.reject_distribution_requests()
    }

    pub fn execute_managed_sdk_package_pin(&mut self) -> Result<(), String> {
        self.require_new_managed_sdk_execution(ReviewedManagedSdkScenario::PackagePin)?;
        self.ensure_managed_sdk_distribution()?;
        let fixture = self.take_managed_sdk_fixture()?;
        let result = process::scaffold_csharp_package(&mut self.scope, &fixture);
        self.reviewed_managed_sdk.fixture = Some(fixture);
        self.reviewed_managed_sdk.execution = Some(result?);
        Ok(())
    }

    pub fn execute_first_managed_sdk_build(&mut self) -> Result<(), String> {
        self.require_new_managed_sdk_execution(ReviewedManagedSdkScenario::Provision)?;
        let poison_path = self.reviewed_managed_sdk.poison_path;
        let fixture = self.take_managed_sdk_fixture()?;
        let result = process::provision_first(&mut self.scope, &fixture, poison_path);
        self.reviewed_managed_sdk.fixture = Some(fixture);
        self.reviewed_managed_sdk.first_build = Some(result?);
        Ok(())
    }

    pub fn execute_second_managed_sdk_build(&mut self) -> Result<(), String> {
        if self.require_managed_sdk_scenario()? != ReviewedManagedSdkScenario::Provision {
            return Err(
                "offline managed SDK reuse belongs only to the provision scenario".to_owned(),
            );
        }
        if self.reviewed_managed_sdk.execution.is_some() {
            return Err("reviewed managed SDK execution completed more than once".to_owned());
        }
        let first = self
            .reviewed_managed_sdk
            .first_build
            .take()
            .ok_or_else(|| "second managed build ran before the first build".to_owned())?;
        let poison_path = self.reviewed_managed_sdk.poison_path;
        let fixture = self.take_managed_sdk_fixture()?;
        let result = process::provision_second(&mut self.scope, &fixture, poison_path, first);
        self.reviewed_managed_sdk.fixture = Some(fixture);
        self.reviewed_managed_sdk.execution = Some(result?);
        self.record_managed_sdk_negative_control()
    }

    pub fn execute_rejected_managed_sdk_build(&mut self) -> Result<(), String> {
        self.require_new_managed_sdk_execution(ReviewedManagedSdkScenario::Rejection)?;
        if self.reviewed_managed_sdk.mutation.is_none() {
            return Err("managed SDK rejection ran before its reviewed mutation".to_owned());
        }
        let poison_path = self.reviewed_managed_sdk.poison_path;
        let fixture = self.take_managed_sdk_fixture()?;
        let result = process::reject(&mut self.scope, &fixture, poison_path);
        self.reviewed_managed_sdk.fixture = Some(fixture);
        self.reviewed_managed_sdk.execution = Some(result?);
        self.record_managed_sdk_negative_control()
    }

    pub fn execute_rust_inert_managed_sdk_build(&mut self) -> Result<(), String> {
        self.require_new_managed_sdk_execution(ReviewedManagedSdkScenario::RustInert)?;
        let fixture = self.take_managed_sdk_fixture()?;
        let result = process::rust_inert(&mut self.scope, &fixture);
        self.reviewed_managed_sdk.fixture = Some(fixture);
        self.reviewed_managed_sdk.execution = Some(result?);
        Ok(())
    }

    pub fn record_reviewed_managed_sdk(
        &mut self,
        assertion: ReviewedManagedSdkAssertion,
    ) -> Result<(), String> {
        let scenario = self.require_managed_sdk_scenario()?;
        let execution = self
            .reviewed_managed_sdk
            .execution
            .as_ref()
            .ok_or_else(|| "reviewed managed SDK Then ran before its completed When".to_owned())?;
        let fixture = self.managed_sdk_fixture()?;
        let (id, unit, value) = match (scenario, assertion) {
            (ReviewedManagedSdkScenario::PackagePin, ReviewedManagedSdkAssertion::PackagePin) => (
                "package.sdk-pin",
                ObservationUnit::Unitless,
                package_pin_value(fixture, execution),
            ),
            (_, ReviewedManagedSdkAssertion::DistributionRequests(expected)) => (
                "distribution-request.count",
                ObservationUnit::Count,
                exact_count(expected, fixture.request_count()),
            ),
            (_, ReviewedManagedSdkAssertion::PublishedInstallations(expected)) => (
                "published-installation.count",
                ObservationUnit::Count,
                exact_count(expected, fixture.published_installations()),
            ),
            (
                ReviewedManagedSdkScenario::Provision,
                ReviewedManagedSdkAssertion::ArchiveRequestedOnce,
            ) => (
                "distribution-request.count",
                ObservationUnit::Count,
                exact_count(1, fixture.request_count()),
            ),
            (
                ReviewedManagedSdkScenario::Provision,
                ReviewedManagedSdkAssertion::CanonicalExecutable,
            ) => (
                "managed-host.executable",
                ObservationUnit::Unitless,
                invocation_projection(fixture, execution, false),
            ),
            (
                ReviewedManagedSdkScenario::Provision,
                ReviewedManagedSdkAssertion::ExactDotnetRoot,
            ) => (
                "managed-host.dotnet-root",
                ObservationUnit::Unitless,
                invocation_projection(fixture, execution, true),
            ),
            (_, ReviewedManagedSdkAssertion::PoisonInvocations(expected)) => (
                "poison-invocation.count",
                ObservationUnit::Count,
                exact_count(expected, fixture.poison_invocations()),
            ),
            (
                ReviewedManagedSdkScenario::Rejection,
                ReviewedManagedSdkAssertion::Rejection(class),
            ) => (
                "provisioning.rejection",
                ObservationUnit::Unitless,
                rejection_value(execution, self.reviewed_managed_sdk.mutation, &class),
            ),
            (_, ReviewedManagedSdkAssertion::EscapeEntries(expected)) => (
                "escape-entry.count",
                ObservationUnit::Count,
                exact_count(expected, fixture.escape_entries()),
            ),
            (_, ReviewedManagedSdkAssertion::PartialStagingArtifacts(expected)) => (
                "partial-staging-artifact.count",
                ObservationUnit::Count,
                exact_count(expected, fixture.partial_staging_artifacts()),
            ),
            (ReviewedManagedSdkScenario::RustInert, ReviewedManagedSdkAssertion::RustNoPin) => (
                "rust-project.sdk-pin",
                ObservationUnit::Unitless,
                rust_pin_value(fixture, execution),
            ),
            (_, assertion) => {
                return Err(format!(
                    "reviewed managed SDK assertion {assertion:?} does not belong to {scenario:?}"
                ))
            }
        };
        self.record_managed_sdk_observation(id, unit, value)
    }

    fn start_managed_sdk_distribution(&mut self, mutation: ArchiveMutation) -> Result<(), String> {
        let mut fixture = self.take_managed_sdk_fixture()?;
        let result = fixture.start_distribution(&mut self.scope, mutation);
        self.reviewed_managed_sdk.fixture = Some(fixture);
        result
    }

    fn ensure_managed_sdk_distribution(&mut self) -> Result<(), String> {
        if !self.managed_sdk_fixture()?.has_distribution() {
            self.start_managed_sdk_distribution(ArchiveMutation::Valid)?;
        }
        Ok(())
    }

    fn managed_sdk_fixture(&self) -> Result<&ManagedSdkFixture, String> {
        self.reviewed_managed_sdk
            .fixture
            .as_ref()
            .ok_or_else(|| "reviewed managed SDK fixture is not installed".to_owned())
    }

    fn take_managed_sdk_fixture(&mut self) -> Result<ManagedSdkFixture, String> {
        self.reviewed_managed_sdk
            .fixture
            .take()
            .ok_or_else(|| "reviewed managed SDK fixture is not installed".to_owned())
    }

    fn require_managed_sdk_scenario(&self) -> Result<ReviewedManagedSdkScenario, String> {
        self.reviewed_managed_sdk
            .scenario
            .ok_or_else(|| "reviewed managed SDK step ran before Background".to_owned())
    }

    fn require_new_managed_sdk_execution(
        &self,
        expected: ReviewedManagedSdkScenario,
    ) -> Result<(), String> {
        let observed = self.require_managed_sdk_scenario()?;
        if observed != expected {
            return Err(format!(
                "reviewed managed SDK execution expected {expected:?}, observed {observed:?}"
            ));
        }
        if self.reviewed_managed_sdk.execution.is_some()
            || self.reviewed_managed_sdk.first_build.is_some()
        {
            return Err("reviewed managed SDK execution ran more than once".to_owned());
        }
        Ok(())
    }

    fn record_managed_sdk_negative_control(&mut self) -> Result<(), String> {
        let scenario = self.require_managed_sdk_scenario()?;
        let fixture = self
            .reviewed_managed_sdk
            .fixture
            .as_ref()
            .ok_or_else(|| "reviewed managed SDK fixture is not installed".to_owned())?;
        let execution = self
            .reviewed_managed_sdk
            .execution
            .as_ref()
            .ok_or_else(|| "managed SDK control ran before execution completed".to_owned())?;
        negative_control::record(
            &mut self.scope,
            scenario,
            fixture,
            execution,
            self.reviewed_managed_sdk.mutation,
        )
    }

    fn record_managed_sdk_observation(
        &mut self,
        id: &'static str,
        unit: ObservationUnit,
        value: ObservationValue,
    ) -> Result<(), String> {
        if !self.reviewed_managed_sdk.recorded.insert(id.to_owned()) {
            return Err(format!(
                "reviewed managed SDK observation `{id}` was recorded more than once"
            ));
        }
        self.scope.record_observation(ObservedObservation::new(
            ObservationId::parse(id).map_err(|error| error.to_string())?,
            unit,
            value,
        ))
    }
}

fn exact_count(expected: u64, actual: Result<u64, String>) -> ObservationValue {
    match actual {
        Ok(actual) if actual == expected => ObservationValue::U64(actual),
        Ok(actual) => ObservationValue::Text(format!("expected {expected}, observed {actual}")),
        Err(error) => ObservationValue::Text(error),
    }
}

fn package_pin_value(
    fixture: &ManagedSdkFixture,
    execution: &ManagedSdkExecution,
) -> ObservationValue {
    let ManagedSdkExecution::PackagePin { scaffold } = execution else {
        return ObservationValue::Text("package pin observed the wrong execution".to_owned());
    };
    if scaffold.exit_code != Some(0) {
        return ObservationValue::Text(format!(
            "C# package scaffold exited {:?}",
            scaffold.exit_code
        ));
    }
    let path = fixture.csharp_package().join("global.json");
    let observed = std::fs::read_to_string(&path)
        .map_err(|error| format!("read {}: {error}", path.display()))
        .and_then(|text| {
            serde_json::from_str::<serde_json::Value>(&text)
                .map_err(|error| format!("parse {}: {error}", path.display()))
        });
    let expected = serde_json::json!({
        "sdk": {
            "version": SDK_VERSION,
            "rollForward": "disable",
            "allowPrerelease": false
        }
    });
    match observed {
        Ok(observed) if observed == expected => {
            ObservationValue::Text(PACKAGE_PIN_PROJECTION.to_owned())
        }
        Ok(observed) => ObservationValue::Text(format!("unexpected global.json: {observed}")),
        Err(error) => ObservationValue::Text(error),
    }
}

fn rust_pin_value(
    fixture: &ManagedSdkFixture,
    execution: &ManagedSdkExecution,
) -> ObservationValue {
    let ManagedSdkExecution::RustInert { scaffold, build } = execution else {
        return ObservationValue::Text("Rust pin observed the wrong execution".to_owned());
    };
    let output = process::combined_output(build);
    if scaffold.exit_code == Some(0)
        && output.contains("no assets/ directory, committed an empty target manifest")
        && output.contains("no .csproj found")
        && !fixture.rust_project().join("global.json").exists()
    {
        ObservationValue::Text(RUST_PIN_PROJECTION.to_owned())
    } else {
        ObservationValue::Text(format!(
            "Rust scaffold-exit={:?}; build-exit={:?}; global-json={}; build-output={output:?}",
            scaffold.exit_code,
            build.exit_code,
            fixture.rust_project().join("global.json").exists()
        ))
    }
}

fn invocation_projection(
    fixture: &ManagedSdkFixture,
    execution: &ManagedSdkExecution,
    roots: bool,
) -> ObservationValue {
    let ManagedSdkExecution::Provision { first, second } = execution else {
        return ObservationValue::Text("invocation oracle observed the wrong execution".to_owned());
    };
    if first.exit_code == Some(0) || second.exit_code == Some(0) {
        return ObservationValue::Text(format!(
            "fixture managed builds unexpectedly succeeded: first={:?}, second={:?}",
            first.exit_code, second.exit_code
        ));
    }
    let invocations = match fixture.dotnet_invocations() {
        Ok(invocations) => invocations
            .into_iter()
            .filter(|invocation| invocation.arguments.trim() != "--version")
            .collect::<Vec<_>>(),
        Err(error) => return ObservationValue::Text(error),
    };
    if invocations.len() != 2 {
        return ObservationValue::Text(format!(
            "expected two managed build invocations, observed {invocations:?}"
        ));
    }
    let cache_root = match fixture.canonical_cache_root() {
        Ok(path) => path,
        Err(error) => return ObservationValue::Text(error),
    };
    if roots {
        qualify_dotnet_roots(fixture, &invocations, &cache_root)
    } else {
        qualify_executables(fixture, &invocations, &cache_root)
    }
}

fn qualify_executables(
    fixture: &ManagedSdkFixture,
    invocations: &[DotnetInvocation],
    cache_root: &std::path::Path,
) -> ObservationValue {
    let executables = invocations
        .iter()
        .map(|invocation| invocation.executable.canonicalize())
        .collect::<Result<Vec<_>, _>>();
    let roots = invocations
        .iter()
        .map(|invocation| invocation.dotnet_root.canonicalize())
        .collect::<Result<Vec<_>, _>>();
    match (executables, roots) {
        (Ok(executables), Ok(roots))
            if executables.len() == 2
                && roots.len() == 2
                && invocations.iter().all(|invocation| {
                    invocation.executable.is_absolute() && invocation.dotnet_root.is_absolute()
                })
                && executables[0] == executables[1]
                && roots[0] == roots[1]
                && fixture.is_published_root(&roots[0], cache_root)
                && executables[0].starts_with(&roots[0]) =>
        {
            ObservationValue::Text(EXECUTABLE_PROJECTION.to_owned())
        }
        (executables, roots) => ObservationValue::Text(format!(
            "managed executable projection differed: executables={executables:?}; roots={roots:?}; records={invocations:?}"
        )),
    }
}

fn qualify_dotnet_roots(
    fixture: &ManagedSdkFixture,
    invocations: &[DotnetInvocation],
    cache_root: &std::path::Path,
) -> ObservationValue {
    let canonical = invocations
        .iter()
        .map(|invocation| invocation.dotnet_root.canonicalize())
        .collect::<Result<Vec<_>, _>>();
    match canonical {
        Ok(paths)
            if paths.len() == 2
                && invocations
                    .iter()
                    .all(|invocation| invocation.dotnet_root.is_absolute())
                && paths[0] == paths[1]
                && fixture.is_published_root(&paths[0], cache_root) =>
        {
            ObservationValue::Text(DOTNET_ROOT_PROJECTION.to_owned())
        }
        Ok(paths) => ObservationValue::Text(format!(
            "managed DOTNET_ROOT projection differed: {paths:?}; records={invocations:?}"
        )),
        Err(error) => ObservationValue::Text(format!("canonicalize DOTNET_ROOT: {error}")),
    }
}

fn rejection_value(
    execution: &ManagedSdkExecution,
    mutation: Option<ArchiveMutation>,
    declared_class: &str,
) -> ObservationValue {
    let ManagedSdkExecution::Rejection { build } = execution else {
        return ObservationValue::Text("rejection oracle observed the wrong execution".to_owned());
    };
    let output = process::combined_output(build);
    rejection_projection(build.exit_code, &output, mutation, declared_class)
}

fn rejection_projection(
    exit_code: Option<i32>,
    output: &str,
    mutation: Option<ArchiveMutation>,
    declared_class: &str,
) -> ObservationValue {
    let expected = match mutation {
        Some(ArchiveMutation::Sha512Mismatch) => ("checksum-mismatch", "SHA-512 mismatch"),
        Some(ArchiveMutation::ParentTraversal) => ("archive", "invalid .NET SDK archive"),
        Some(ArchiveMutation::ReportedVersionMismatch) => {
            ("invalid-install", "invalid provisioned .NET SDK")
        }
        Some(ArchiveMutation::Valid) | None => {
            return ObservationValue::Text("rejection has no reviewed mutation".to_owned())
        }
    };
    if declared_class == expected.0
        && exit_code.is_some_and(|code| code != 0)
        && output.contains(expected.1)
    {
        ObservationValue::Text(REJECTION_PROJECTION.to_owned())
    } else {
        ObservationValue::Text(format!(
            "declared={declared_class:?}; expected={expected:?}; exit={:?}; output={output:?}",
            exit_code
        ))
    }
}

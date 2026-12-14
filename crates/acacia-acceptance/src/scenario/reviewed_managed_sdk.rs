mod fixture;
mod process;

use std::collections::BTreeSet;

use crate::{AcceptanceWorld, FixtureSourceKind, FixtureWorkspace};

use fixture::{ManagedSdkFixture, SDK_VERSION};
use process::ManagedSdkExecution;

const FIXTURE_NAME: &str = "managed_sdk";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReviewedManagedSdkScenario {
    PackagePin,
    RustInert,
}

impl ReviewedManagedSdkScenario {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "managed-sdk-project-pin-001" => Ok(Self::PackagePin),
            "managed-sdk-rust-inert-001" => Ok(Self::RustInert),
            other => Err(format!("reviewed managed SDK binding does not own scenario `{other}`")),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReviewedManagedSdkAssertion {
    PackagePin,
    DistributionRequests(u64),
    PublishedInstallations(u64),
    RustNoPin,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedManagedSdkDriver {
    scenario: Option<ReviewedManagedSdkScenario>,
    fixture: Option<ManagedSdkFixture>,
    execution: Option<ManagedSdkExecution>,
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
        let workspace = FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        self.reviewed_managed_sdk.fixture = Some(ManagedSdkFixture::new(&self.scope)?);
        self.reviewed_managed_sdk.scenario = Some(scenario);
        Ok(())
    }

    pub fn require_empty_managed_sdk_cache(&self) -> Result<(), String> {
        self.managed_sdk_fixture()?.require_empty_cache()
    }

    pub fn make_managed_sdk_distribution_unavailable(&mut self) -> Result<(), String> {
        self.ensure_managed_sdk_distribution()?;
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

    pub fn execute_rust_inert_managed_sdk_build(&mut self) -> Result<(), String> {
        self.require_new_managed_sdk_execution(ReviewedManagedSdkScenario::RustInert)?;
        let fixture = self.take_managed_sdk_fixture()?;
        let result = process::rust_inert(&mut self.scope, &fixture);
        self.reviewed_managed_sdk.fixture = Some(fixture);
        self.reviewed_managed_sdk.execution = Some(result?);
        Ok(())
    }

    pub fn record_reviewed_managed_sdk(&mut self, assertion: ReviewedManagedSdkAssertion) -> Result<(), String> {
        let scenario = self.require_managed_sdk_scenario()?;
        let execution = self
            .reviewed_managed_sdk
            .execution
            .as_ref()
            .ok_or_else(|| "reviewed managed SDK Then ran before its completed When".to_owned())?;
        let fixture = self.managed_sdk_fixture()?;
        let (id, result) = match (scenario, assertion) {
            (ReviewedManagedSdkScenario::PackagePin, ReviewedManagedSdkAssertion::PackagePin) => {
                ("package.sdk-pin", verify_package_pin(fixture, execution))
            }
            (_, ReviewedManagedSdkAssertion::DistributionRequests(expected)) => (
                "distribution-request.count",
                exact_count("distribution requests", expected, fixture.request_count()),
            ),
            (_, ReviewedManagedSdkAssertion::PublishedInstallations(expected)) => (
                "published-installation.count",
                exact_count("published installations", expected, fixture.published_installations()),
            ),
            (ReviewedManagedSdkScenario::RustInert, ReviewedManagedSdkAssertion::RustNoPin) => {
                ("rust-project.sdk-pin", verify_rust_pin(fixture, execution))
            }
            (_, assertion) => {
                return Err(format!(
                    "reviewed managed SDK assertion {assertion:?} does not belong to {scenario:?}"
                ));
            }
        };
        if !self.reviewed_managed_sdk.recorded.insert(id.to_owned()) {
            return Err(format!(
                "reviewed managed SDK observation `{id}` was recorded more than once"
            ));
        }
        result
    }

    fn ensure_managed_sdk_distribution(&mut self) -> Result<(), String> {
        if !self.managed_sdk_fixture()?.has_distribution() {
            let mut fixture = self.take_managed_sdk_fixture()?;
            let result = fixture.start_distribution(&mut self.scope);
            self.reviewed_managed_sdk.fixture = Some(fixture);
            return result;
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

    fn require_new_managed_sdk_execution(&self, expected: ReviewedManagedSdkScenario) -> Result<(), String> {
        let observed = self.require_managed_sdk_scenario()?;
        if observed != expected {
            return Err(format!(
                "reviewed managed SDK execution expected {expected:?}, observed {observed:?}"
            ));
        }
        if self.reviewed_managed_sdk.execution.is_some() {
            return Err("reviewed managed SDK execution ran more than once".to_owned());
        }
        Ok(())
    }
}

fn exact_count(label: &str, expected: u64, actual: Result<u64, String>) -> Result<(), String> {
    match actual {
        Ok(actual) if actual == expected => Ok(()),
        Ok(actual) => Err(format!("{label}: expected {expected}, observed {actual}")),
        Err(error) => Err(error),
    }
}

fn verify_package_pin(fixture: &ManagedSdkFixture, execution: &ManagedSdkExecution) -> Result<(), String> {
    let ManagedSdkExecution::PackagePin { scaffold } = execution else {
        return Err("package pin observed the wrong execution".to_owned());
    };
    if scaffold.exit_code != Some(0) {
        return Err(format!("C# package scaffold exited {:?}", scaffold.exit_code));
    }
    let path = fixture.csharp_package().join("global.json");
    let observed = std::fs::read_to_string(&path)
        .map_err(|error| format!("read {}: {error}", path.display()))
        .and_then(|text| {
            serde_json::from_str::<serde_json::Value>(&text)
                .map_err(|error| format!("parse {}: {error}", path.display()))
        })?;
    let expected = serde_json::json!({
        "sdk": {
            "version": SDK_VERSION,
            "rollForward": "disable",
            "allowPrerelease": false
        }
    });
    if observed == expected {
        Ok(())
    } else {
        Err(format!("unexpected global.json: {observed}"))
    }
}

fn verify_rust_pin(fixture: &ManagedSdkFixture, execution: &ManagedSdkExecution) -> Result<(), String> {
    let ManagedSdkExecution::RustInert { scaffold, build } = execution else {
        return Err("Rust pin observed the wrong execution".to_owned());
    };
    let output = process::combined_output(build);
    if scaffold.exit_code == Some(0)
        && output.contains("no assets/ directory, committed an empty target manifest")
        && output.contains("no .csproj found")
        && !fixture.rust_project().join("global.json").exists()
    {
        Ok(())
    } else {
        Err(format!(
            "Rust scaffold-exit={:?}; build-exit={:?}; global-json={}; build-output={output:?}",
            scaffold.exit_code,
            build.exit_code,
            fixture.rust_project().join("global.json").exists()
        ))
    }
}

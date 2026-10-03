use std::time::Duration;

use super::{
    AcceptancePartition, DotnetTestCommand, DotnetTrxArtifact, EvidencePolicy, HostExpectations,
    HostPlatform, LibtestSelection, LibtestSuite, RequiredCapabilityKind, Step, StepResource,
    UiPlatform,
};
use crate::cargo_target::CargoTestTarget;
use crate::fixtures::{self, Fixture};
pub(crate) use crate::import_artifacts::IMPORT_FIXTURE_WORKER;
use crate::managed_artifacts::{
    MANAGED_HTTP_LIBRARY, MANAGED_NET_LIBRARY, MANAGED_RUNTIME_LIBRARY,
};
use crate::rows::{Host, Row};

impl Host {
    const fn platform(self) -> HostPlatform {
        match self {
            Self::LinuxX86_64 => HostPlatform::LinuxX86_64,
            Self::MacOsAarch64 => HostPlatform::MacOsAarch64,
        }
    }
}

fn row_step(row: &Row, evidence: EvidencePolicy) -> Step {
    let mut step =
        Step::command(row.id, row.name, "cargo", row.args.clone()).with_evidence(evidence);
    if let Some(host) = row.host {
        step = step.requiring_host(host.platform());
    }
    for &(key, value) in &row.env {
        step = step.with_env(key, value);
    }
    for &(key, relative_path) in &row.workspace_env {
        step = step.with_workspace_env(key, relative_path);
    }
    for &path in &row.executables {
        step = step.requiring_workspace_executable(path);
    }
    for &dependency in &row.after {
        step = step.after(dependency);
    }
    step.with_timeout(Duration::from_secs(row.timeout))
}

fn libtest_step(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    selection: LibtestSelection,
    required_suites: Vec<LibtestSuite>,
) -> Step {
    Step::command(id, name, "cargo", args)
        .with_evidence(EvidencePolicy::libtest(selection, required_suites))
}

fn fixture_step(id: &'static str, name: &'static str, fixture: &Fixture) -> Step {
    Step::command(id, name, "cargo", fixture.step_args())
        .with_artifact_evidence()
        .producing_workspace_executable(fixture.published)
}

fn nextest_step(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    selection: LibtestSelection,
    required_suites: Vec<LibtestSuite>,
) -> Step {
    Step::command(id, name, "cargo", args)
        .with_evidence(EvidencePolicy::nextest(selection, required_suites))
}

fn dotnet_test_step(
    id: &'static str,
    name: &'static str,
    package: &'static str,
    command: DotnetTestCommand,
) -> Step {
    assert_eq!(
        command.project_name(),
        Some(package),
        "dotnet step package must match the csproj project name"
    );
    let trx_path = command.trx.path;
    let args = command.args();
    Step::command(id, name, "dotnet", args)
        .with_evidence(EvidencePolicy::dotnet_test(command))
        .producing_workspace_evidence(trx_path)
}

fn required_libtest_step(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    capability: RequiredCapabilityKind,
    selection: LibtestSelection,
    required_suites: Vec<LibtestSuite>,
) -> Step {
    let step = Step::command(id, name, "cargo", args).with_evidence(
        EvidencePolicy::required_libtest(capability, selection, required_suites),
    );
    if capability.uses_gpu_device() {
        step.with_env("ACACIA_REQUIRE_GPU", "1")
            .with_env("ACACIA_GPU_TEST_ADAPTER", "hardware")
    } else {
        step
    }
}

fn required_ui_libtest_step(
    id: &'static str,
    name: &'static str,
    platform: UiPlatform,
    args: Vec<&'static str>,
    selection: LibtestSelection,
    required_suites: Vec<LibtestSuite>,
) -> Step {
    let capability = match platform {
        UiPlatform::LinuxKde => RequiredCapabilityKind::LinuxKdeGui,
        UiPlatform::MacOs => RequiredCapabilityKind::MacOsGui,
    };
    Step::ui(id, name, platform, "cargo", args).with_evidence(EvidencePolicy::required_libtest(
        capability,
        selection,
        required_suites,
    ))
}

include!("verify_steps/baseline.rs");
include!("verify_steps/acceptance.rs");
include!("verify_steps/breadth.rs");
include!("verify_steps/coreclr.rs");
include!("verify_steps/coroutines.rs");
include!("verify_steps/editor.rs");
#[path = "verify_steps/feature_coverage.rs"]
mod feature_coverage;
use feature_coverage::feature_coverage_steps;
include!("verify_steps/managed_tests.rs");
include!("verify_steps/macro_diagnostics.rs");
include!("verify_steps/package_tests.rs");
include!("verify_steps/project_tests.rs");
include!("verify_steps/gpu_inventory.rs");
include!("verify_steps/platform.rs");
include!("verify_steps/video.rs");
include!("verify_steps/isolation.rs");
include!("verify_steps/release.rs");
include!("verify_steps/server_features.rs");
include!("verify_steps/quality.rs");

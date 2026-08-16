use std::time::Duration;

use super::{
    current_host_triple, AcceptancePartition, CargoTestTarget, DotnetTestCommand,
    DotnetTestIdentity, DotnetTrxArtifact, EvidencePolicy, HostExpectations, HostPlatform,
    LibtestOutcome, LibtestSelection, LibtestSuite, RequiredCapabilityKind, Step, StepResource,
    UiPlatform,
};
pub(crate) use crate::import_artifacts::{IMPORT_FIXTURE_WORKER, IMPORT_FIXTURE_WORKER_BUILD_ARGS};
use crate::managed_artifacts::{
    MANAGED_HTTP_LIBRARY, MANAGED_NET_LIBRARY, MANAGED_RUNTIME_LIBRARY,
};

#[path = "verify_steps/inventories.rs"]
pub(crate) mod inventories;

pub(crate) fn validate_passed_inventories() -> Result<(), String> {
    inventories::validate()
}

fn libtest_step(
    id: &'static str,
    name: &'static str,
    args: Vec<&'static str>,
    selection: LibtestSelection,
    required_suites: Vec<LibtestSuite>,
) -> Step {
    let required_suites = recorded_passed_inventories(id, required_suites);
    Step::command(id, name, "cargo", args)
        .with_evidence(EvidencePolicy::libtest(selection, required_suites))
}

/// Hands each suite the names it was recorded running.
///
/// This is the only place the step id and the suite meet, which is why the
/// attachment happens here rather than where the suites are declared: a step
/// file lists what must be covered, and the inventory says what ran.
fn recorded_passed_inventories(id: &'static str, suites: Vec<LibtestSuite>) -> Vec<LibtestSuite> {
    suites
        .into_iter()
        .map(|suite| {
            suite.with_recorded_inventory(|package, target_key, host| {
                inventories::names_for(id, package, target_key, host).map(<[String]>::to_vec)
            })
        })
        .collect()
}

fn dotnet_test_step(
    id: &'static str,
    name: &'static str,
    package: &'static str,
    command: DotnetTestCommand,
    required_tests: Vec<DotnetTestIdentity>,
) -> Step {
    assert_eq!(
        command.project_name(),
        Some(package),
        "dotnet inventory package must match the csproj project name"
    );
    let trx_path = command.trx.path;
    let args = command.args();
    let target_key = inventories::DOTNET_TARGET_KEY;
    let passed_inventory = current_host_triple().and_then(|host| {
        inventories::names_for(id, package, target_key, host).map(<[String]>::to_vec)
    });
    let evidence = EvidencePolicy::dotnet_test(command, required_tests, passed_inventory);
    Step::command(id, name, "dotnet", args)
        .with_evidence(evidence)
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
    let required_suites = recorded_passed_inventories(id, required_suites);
    let step = Step::command(id, name, "cargo", args).with_evidence(
        EvidencePolicy::required_libtest(capability, selection, required_suites),
    );
    if capability == RequiredCapabilityKind::GpuAdapter {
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
    let required_suites = recorded_passed_inventories(id, required_suites);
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
include!("verify_steps/editor.rs");
include!("verify_steps/managed_tests.rs");
include!("verify_steps/package_tests.rs");
include!("verify_steps/gpu_inventory.rs");
include!("verify_steps/platform.rs");
include!("verify_steps/isolation.rs");
include!("verify_steps/release.rs");
include!("verify_steps/quality.rs");

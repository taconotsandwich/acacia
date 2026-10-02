use crate::{
    acceptance_artifacts::{ACCEPTANCE_TEST_WORKER, ACCEPTANCE_WASM_BINDGEN},
    acceptance_catalog::ACCEPTANCE_CATALOG_PATHS,
    target_device_artifacts::{TargetRuntimeProbe, ACCEPTANCE_TARGET_DEVICE_RUNNER},
};

#[cfg(windows)]
pub(crate) const ACCEPTANCE_ACACIA_CLI: &str = "target/acacia-dev/acceptance-cli/debug/acacia.exe";
#[cfg(not(windows))]
pub(crate) const ACCEPTANCE_ACACIA_CLI: &str = "target/acacia-dev/acceptance-cli/debug/acacia";

#[cfg(windows)]
pub(crate) const ACCEPTANCE_EDITOR_UI_DRIVER: &str =
    "target/acacia-dev/acceptance-editor-driver/debug/acacia-editor-shell.exe";
#[cfg(not(windows))]
pub(crate) const ACCEPTANCE_EDITOR_UI_DRIVER: &str =
    "target/acacia-dev/acceptance-editor-driver/debug/acacia-editor-shell";

const ACCEPTANCE_COMMAND: [&str; 5] = ["test", "-p", "acacia-acceptance", "--test", "acceptance"];
const AUTOMATION_ENV: &str = "ACACIA_ACCEPTANCE_AUTOMATION";
const ENVIRONMENT_ENV: &str = "ACACIA_ACCEPTANCE_ENVIRONMENT";
const TARGET_ENV: &str = "ACACIA_ACCEPTANCE_TARGET";
const CONTAINMENT_ENV: &str = "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT";
const NATIVE_FFI_ENV: &str = "ACACIA_REQUIRE_NATIVE_FFI";
const UNIX_EDITOR_ENV: &str = "ACACIA_REQUIRE_UNIX_EDITOR_HOST";
const GPU_ENV: &str = "ACACIA_REQUIRE_GPU";
const DOTNET_ENV: &str = "ACACIA_REQUIRE_DOTNET";
const ANDROID_TOOLCHAIN_ENV: &str = "ACACIA_REQUIRE_ANDROID_TOOLCHAIN";
const BARE_TOOLCHAIN_ENV: &str = "ACACIA_REQUIRE_BARE_TOOLCHAIN";
const WEB_TOOLCHAIN_ENV: &str = "ACACIA_REQUIRE_WEB_TOOLCHAIN";
const TARGET_DEVICE_ENV: &str = "ACACIA_REQUIRE_TARGET_DEVICE";
const TARGET_DEVICE_RUNNER_PATH_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_RUNNER_PATH";
const TARGET_RUNTIME_PACKAGE_PATH_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_RUNTIME_PACKAGE_PATH";
const TARGET_RUNTIME_EXECUTABLE_PATH_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_RUNTIME_EXECUTABLE_PATH";
// Fixture executables are captured under the acceptance size cap, which measures
// a shipped-shaped binary; the dev profile's debuginfo is not part of that shape.
pub(crate) const FIXTURE_DEBUGINFO_ENV: &str = "CARGO_PROFILE_DEV_DEBUG";
const ACCEPTANCE_PRODUCER_TARGET: &str = "target/acacia-dev/acceptance-producer";

fn acceptance_cli_step() -> Step {
    Step::command(
        "acceptance.fixture-acacia-cli",
        "acceptance Acacia CLI fixture",
        "cargo",
        vec![
            "build",
            "-p",
            "acacia-cli",
            "--bin",
            "acacia",
            "--target-dir",
            "target/acacia-dev/acceptance-cli",
            "--features",
            "full,acacia-editor-cli/import-worker-fixtures,dotnet-sdk-acceptance",
        ],
    )
    .with_artifact_evidence()
    .with_env(FIXTURE_DEBUGINFO_ENV, "0")
    .producing_workspace_executable(ACCEPTANCE_ACACIA_CLI)
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
}

fn acceptance_editor_ui_driver_step() -> Step {
    Step::command(
        "acceptance.fixture-editor-ui-driver",
        "acceptance editor UI driver fixture",
        "cargo",
        vec![
            "build",
            "-p",
            "acacia-editor-shell",
            "--bin",
            "acacia-editor-shell",
            "--no-default-features",
            "--features",
            "acceptance-hierarchy-driver",
            "--target-dir",
            "target/acacia-dev/acceptance-editor-driver",
        ],
    )
    .with_artifact_evidence()
    .with_env(FIXTURE_DEBUGINFO_ENV, "0")
    .producing_workspace_executable(ACCEPTANCE_EDITOR_UI_DRIVER)
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
}

fn acceptance_test_worker_step() -> Step {
    Step::command(
        "acceptance.fixture-test-worker",
        "acceptance libtest worker fixture",
        "cargo",
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--target-dir",
            ACCEPTANCE_PRODUCER_TARGET,
            "--",
            "acceptance-test-worker",
        ],
    )
    .with_artifact_evidence()
    .producing_workspace_executable(ACCEPTANCE_TEST_WORKER)
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
}

fn acceptance_wasm_bindgen_step() -> Step {
    Step::command(
        "acceptance.fixture-wasm-bindgen",
        "acceptance locked wasm-bindgen fixture",
        "cargo",
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--target-dir",
            ACCEPTANCE_PRODUCER_TARGET,
            "--",
            "acceptance-wasm-bindgen",
        ],
    )
    .with_artifact_evidence()
    .producing_workspace_executable(ACCEPTANCE_WASM_BINDGEN)
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(1_200))
}

fn acceptance_target_device_runner_step() -> Step {
    Step::command(
        "acceptance.fixture-target-device-runner",
        "acceptance target-device runner fixture",
        "cargo",
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--target-dir",
            ACCEPTANCE_PRODUCER_TARGET,
            "--",
            "acceptance-target-device-runner",
        ],
    )
    .with_artifact_evidence()
    .producing_workspace_executable(ACCEPTANCE_TARGET_DEVICE_RUNNER)
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
}

fn acceptance_target_runtime_step(probe: TargetRuntimeProbe) -> Step {
    // Only a macOS host can package the iOS simulator build.
    let (id, name, host) = match probe {
        TargetRuntimeProbe::Android => (
            "acceptance.fixture-target-runtime-android",
            "acceptance Android target-runtime probe fixture",
            HostPlatform::UnixDesktop,
        ),
        TargetRuntimeProbe::Ios => (
            "acceptance.fixture-target-runtime-ios",
            "acceptance iOS target-runtime probe fixture",
            HostPlatform::MacOsAarch64,
        ),
    };
    Step::command(
        id,
        name,
        "cargo",
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--target-dir",
            ACCEPTANCE_PRODUCER_TARGET,
            "--",
            "acceptance-target-runtime-probe",
            probe.name(),
            ACCEPTANCE_ACACIA_CLI,
            IMPORT_FIXTURE_WORKER,
        ],
    )
    .with_artifact_evidence()
    .requiring_workspace_executable(ACCEPTANCE_ACACIA_CLI)
    .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
    .producing_workspace_artifact(probe.package())
    .producing_workspace_artifact(probe.executable())
    .requiring_host(host)
    // Each run packages a fresh copy of the probe, cross-building its runtime.
    .with_timeout(Duration::from_secs(3_600))
}

fn acceptance_feature_contract_step() -> Step {
    nextest_step(
        "acceptance.feature-contract",
        "acceptance feature contract tests",
        vec![
            "nextest",
            "run",
            "-p",
            "acacia-acceptance",
            "--test",
            "feature_contract",
        ],
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-acceptance",
            CargoTestTarget::IntegrationTest("feature_contract"),
        )],
    )
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
}

fn acceptance_runner_step(
    id: &'static str,
    name: &'static str,
    evidence_path: &'static str,
    partition: AcceptancePartition,
    timeout: Duration,
) -> Step {
    let mut step = Step::command(id, name, "cargo", ACCEPTANCE_COMMAND.to_vec())
        .with_evidence(EvidencePolicy::acceptance_artifact(
            evidence_path,
            partition,
        ))
        .with_env(AUTOMATION_ENV, "automated")
        .with_env(ENVIRONMENT_ENV, partition.environment())
        .with_workspace_env("ACACIA_ACCEPTANCE_EVIDENCE", evidence_path)
        .producing_workspace_evidence(evidence_path)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(timeout);
    match partition.platform_target() {
        Some(target) => step = step.with_env(TARGET_ENV, target),
        None => step = step.without_env(TARGET_ENV),
    }
    step
}

fn with_capabilities(mut step: Step, capabilities: &[&'static str]) -> Step {
    for capability in capabilities {
        step = step.with_env(capability, "1");
    }
    step
}

fn with_executable(step: Step, environment_variable: &'static str, artifact: &'static str) -> Step {
    step.with_workspace_env(environment_variable, artifact)
        .requiring_workspace_executable(artifact)
}

fn with_artifact(step: Step, environment_variable: &'static str, artifact: &'static str) -> Step {
    step.with_workspace_env(environment_variable, artifact)
        .requiring_workspace_artifact(artifact)
}

fn with_target_runtime(step: Step, probe: TargetRuntimeProbe) -> Step {
    let step = with_executable(
        step,
        TARGET_DEVICE_RUNNER_PATH_ENV,
        ACCEPTANCE_TARGET_DEVICE_RUNNER,
    );
    let step = with_artifact(step, TARGET_RUNTIME_PACKAGE_PATH_ENV, probe.package());
    with_artifact(step, TARGET_RUNTIME_EXECUTABLE_PATH_ENV, probe.executable())
}

fn with_acceptance_executables(step: Step) -> Step {
    let step = with_executable(step, "ACACIA_ACCEPTANCE_ACACIA_PATH", ACCEPTANCE_ACACIA_CLI);
    let step = with_executable(
        step,
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
        IMPORT_FIXTURE_WORKER,
    );
    with_executable(
        step,
        "ACACIA_ACCEPTANCE_EDITOR_UI_DRIVER_PATH",
        ACCEPTANCE_EDITOR_UI_DRIVER,
    )
}

fn acceptance_partition_steps(partitions: &[AcceptancePartition]) -> Vec<Step> {
    let headless = acceptance_runner_step(
        "acceptance.automated-headless-scenarios",
        "automated headless acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-headless.ndjson",
        AcceptancePartition::Headless,
        Duration::from_secs(3_600),
    );
    let headless = with_capabilities(
        headless,
        &[CONTAINMENT_ENV, NATIVE_FFI_ENV, BARE_TOOLCHAIN_ENV],
    );
    let headless = with_executable(
        headless,
        "ACACIA_ACCEPTANCE_ACACIA_PATH",
        ACCEPTANCE_ACACIA_CLI,
    );
    let headless = with_executable(
        headless,
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
        IMPORT_FIXTURE_WORKER,
    );
    let headless = with_executable(
        headless,
        "ACACIA_ACCEPTANCE_TEST_PATH",
        ACCEPTANCE_TEST_WORKER,
    );

    let network = acceptance_runner_step(
        "acceptance.automated-network-scenarios",
        "automated network acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-network.ndjson",
        AcceptancePartition::Network,
        Duration::from_secs(600),
    );

    let editor = acceptance_runner_step(
        "acceptance.automated-editor-scenarios",
        "automated Unix editor acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-editor.ndjson",
        AcceptancePartition::Editor,
        Duration::from_secs(1_200),
    );
    let editor = with_capabilities(editor, &[UNIX_EDITOR_ENV, CONTAINMENT_ENV]);
    let editor = with_executable(
        editor,
        "ACACIA_ACCEPTANCE_ACACIA_PATH",
        ACCEPTANCE_ACACIA_CLI,
    );
    let editor = with_executable(
        editor,
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
        IMPORT_FIXTURE_WORKER,
    );
    let editor = with_executable(
        editor,
        "ACACIA_ACCEPTANCE_EDITOR_UI_DRIVER_PATH",
        ACCEPTANCE_EDITOR_UI_DRIVER,
    );

    let gpu = acceptance_runner_step(
        "acceptance.automated-gpu-scenarios",
        "automated GPU acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-gpu.ndjson",
        AcceptancePartition::Gpu,
        Duration::from_secs(600),
    );
    let gpu = with_capabilities(gpu, &[GPU_ENV, CONTAINMENT_ENV]);
    let gpu = with_executable(gpu, "ACACIA_ACCEPTANCE_TEST_PATH", ACCEPTANCE_TEST_WORKER);

    let managed = acceptance_runner_step(
        "acceptance.automated-managed-scenarios",
        "automated managed acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-managed.ndjson",
        AcceptancePartition::Managed,
        Duration::from_secs(3_600),
    );
    let managed = with_capabilities(managed, &[NATIVE_FFI_ENV, DOTNET_ENV, CONTAINMENT_ENV]);
    let managed = with_executable(
        managed,
        "ACACIA_ACCEPTANCE_TEST_PATH",
        ACCEPTANCE_TEST_WORKER,
    );

    let android_build = acceptance_runner_step(
        "acceptance.automated-platform-android-arm64-scenarios",
        "automated Android arm64 build acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-platform-android-arm64.ndjson",
        AcceptancePartition::AndroidArm64,
        Duration::from_secs(3_600),
    );
    let android_build = with_capabilities(android_build, &[ANDROID_TOOLCHAIN_ENV, CONTAINMENT_ENV]);
    let android_build = with_executable(
        android_build,
        "ACACIA_ACCEPTANCE_TEST_PATH",
        ACCEPTANCE_TEST_WORKER,
    );
    let android_build = with_executable(
        android_build,
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
        IMPORT_FIXTURE_WORKER,
    );

    let web_build = acceptance_runner_step(
        "acceptance.automated-platform-web-wasm32-scenarios",
        "automated Web build acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-platform-web-wasm32.ndjson",
        AcceptancePartition::WebWasm32,
        Duration::from_secs(3_600),
    );
    let web_build = with_capabilities(web_build, &[WEB_TOOLCHAIN_ENV, CONTAINMENT_ENV]);
    let web_build = with_executable(
        web_build,
        "ACACIA_ACCEPTANCE_TEST_PATH",
        ACCEPTANCE_TEST_WORKER,
    );
    let web_build = with_executable(
        web_build,
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
        IMPORT_FIXTURE_WORKER,
    );
    let web_build = with_executable(
        web_build,
        "ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH",
        ACCEPTANCE_WASM_BINDGEN,
    );

    let windows = acceptance_runner_step(
        "acceptance.automated-platform-windows-scenarios",
        "automated Windows runtime acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-platform-windows.ndjson",
        AcceptancePartition::Windows,
        Duration::from_secs(3_600),
    );
    let windows = with_capabilities(windows, &[TARGET_DEVICE_ENV, CONTAINMENT_ENV]);

    let ios = acceptance_runner_step(
        "acceptance.automated-platform-ios-scenarios",
        "automated iOS runtime acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-platform-ios.ndjson",
        AcceptancePartition::Ios,
        Duration::from_secs(3_600),
    );
    let ios = with_capabilities(ios, &[TARGET_DEVICE_ENV, CONTAINMENT_ENV]);
    // Its package is built only on macOS, so elsewhere the row is unavailable
    // instead of failing on a missing input.
    let ios =
        with_target_runtime(ios, TargetRuntimeProbe::Ios).requiring_host(HostPlatform::MacOsAarch64);

    let android = acceptance_runner_step(
        "acceptance.automated-platform-android-scenarios",
        "automated Android runtime acceptance scenarios",
        "target/acacia-dev/evidence/acceptance-platform-android.ndjson",
        AcceptancePartition::Android,
        Duration::from_secs(3_600),
    );
    let android = with_capabilities(android, &[TARGET_DEVICE_ENV, CONTAINMENT_ENV]);
    let android = with_target_runtime(android, TargetRuntimeProbe::Android);

    [
        (AcceptancePartition::Headless, headless),
        (AcceptancePartition::Network, network),
        (AcceptancePartition::Editor, editor),
        (AcceptancePartition::Gpu, gpu),
        (AcceptancePartition::Managed, managed),
        (AcceptancePartition::AndroidArm64, android_build),
        (AcceptancePartition::WebWasm32, web_build),
        (AcceptancePartition::Windows, windows),
        (AcceptancePartition::Ios, ios),
        (AcceptancePartition::Android, android),
    ]
    .into_iter()
    .filter_map(|(partition, step)| partitions.contains(&partition).then_some(step))
    .collect()
}

fn complete_acceptance_catalog_step() -> Step {
    let mut args = vec!["run", "-p", "acacia-dev", "--", "acceptance-catalog"];
    args.extend(ACCEPTANCE_CATALOG_PATHS);
    let mut step = Step::command(
        "acceptance.complete-catalog",
        "complete acceptance catalog qualification",
        "cargo",
        args,
    )
    .with_evidence(EvidencePolicy::acceptance_catalog(
        ACCEPTANCE_CATALOG_PATHS.to_vec(),
    ))
    .requiring_host(HostPlatform::UnixDesktop)
    .no_cache()
    .with_timeout(Duration::from_secs(600));
    for path in ACCEPTANCE_CATALOG_PATHS {
        step = step.requiring_workspace_artifact(path);
    }
    step
}

fn acceptance_setup_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
        acceptance_cli_step(),
        acceptance_editor_ui_driver_step(),
        acceptance_test_worker_step(),
        acceptance_wasm_bindgen_step(),
        acceptance_feature_contract_step(),
    ]
}

pub(crate) fn headless_acceptance_steps() -> Vec<Step> {
    let mut steps = acceptance_setup_steps();
    steps.extend(
        acceptance_partition_steps(&AcceptancePartition::ALL)
            .into_iter()
            .filter(|step| !step.requires_target_device()),
    );
    steps
}

/// The runner and the packaged probes the mobile target-device rows launch.
fn target_runtime_producer_steps(partitions: &[AcceptancePartition]) -> Vec<Step> {
    let probes = [
        (AcceptancePartition::Ios, TargetRuntimeProbe::Ios),
        (AcceptancePartition::Android, TargetRuntimeProbe::Android),
    ]
    .into_iter()
    .filter(|(partition, _)| partitions.contains(partition))
    .map(|(_, probe)| acceptance_target_runtime_step(probe))
    .collect::<Vec<_>>();
    if probes.is_empty() {
        return probes;
    }
    let mut steps = vec![acceptance_target_device_runner_step()];
    steps.extend(probes);
    steps
}

pub(crate) fn target_device_acceptance_steps(partitions: &[AcceptancePartition]) -> Vec<Step> {
    let rows = acceptance_partition_steps(partitions);
    debug_assert_eq!(rows.len(), partitions.len());
    debug_assert!(rows.iter().all(Step::requires_target_device));
    let mut steps = target_runtime_producer_steps(partitions);
    steps.extend(rows);
    steps
}

pub(crate) fn acceptance_steps() -> Vec<Step> {
    let mut steps = acceptance_setup_steps();
    steps.extend(target_runtime_producer_steps(&AcceptancePartition::ALL));
    let partitions = acceptance_partition_steps(&AcceptancePartition::ALL);
    debug_assert_eq!(partitions.len(), AcceptancePartition::ALL.len());
    steps.extend(partitions);
    steps.push(complete_acceptance_catalog_step());
    steps
}

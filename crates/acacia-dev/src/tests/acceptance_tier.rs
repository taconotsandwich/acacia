use std::collections::{BTreeMap, BTreeSet};

use crate::{
    acceptance_artifacts::{ACCEPTANCE_TEST_WORKER, ACCEPTANCE_WASM_BINDGEN},
    acceptance_catalog::ACCEPTANCE_CATALOG_PATHS,
    target_device_artifacts::{TargetRuntimeProbe, ACCEPTANCE_TARGET_DEVICE_RUNNER},
};

const RUNNER_PREFIX: &str = "acceptance.automated-";

fn acceptance_runners(steps: &[Step]) -> Vec<&Step> {
    steps
        .iter()
        .filter(|step| step.id.as_str().starts_with(RUNNER_PREFIX))
        .collect()
}

fn required_paths(step: &Step) -> Vec<&str> {
    step.required_artifacts
        .iter()
        .map(|artifact| artifact.path)
        .collect()
}

fn capability_environment(step: &Step) -> BTreeSet<&str> {
    step.env
        .iter()
        .filter_map(|(key, value)| {
            (key.starts_with("ACACIA_REQUIRE_") && *value == "1").then_some(*key)
        })
        .collect()
}

#[test]
fn acceptance_tier_provisions_every_reviewed_partition_and_exact_worker() {
    let steps = acceptance_steps();
    assert_eq!(steps.len(), 20);

    let expected_fixtures = BTreeMap::from([
        ("import.fixture-worker", IMPORT_FIXTURE_WORKER),
        ("acceptance.fixture-acacia-cli", ACCEPTANCE_ACACIA_CLI),
        (
            "acceptance.fixture-editor-ui-driver",
            ACCEPTANCE_EDITOR_UI_DRIVER,
        ),
        ("acceptance.fixture-test-worker", ACCEPTANCE_TEST_WORKER),
        ("acceptance.fixture-wasm-bindgen", ACCEPTANCE_WASM_BINDGEN),
        (
            "acceptance.fixture-target-device-runner",
            ACCEPTANCE_TARGET_DEVICE_RUNNER,
        ),
    ]);
    for (fixture_id, path) in expected_fixtures {
        let fixture = steps
            .iter()
            .find(|step| step.id.as_str() == fixture_id)
            .unwrap_or_else(|| panic!("acceptance tier must provision `{fixture_id}`"));
        assert_eq!(fixture.produced_artifacts.len(), 1);
        assert_eq!(fixture.produced_artifacts[0].path, path);
        assert_eq!(
            fixture.produced_artifacts[0].kind,
            crate::verify::ArtifactKind::Executable
        );
        assert!(
            fixture.configuration_error().is_none(),
            "{fixture_id}: {:?}",
            fixture.configuration_error()
        );
    }

    let cli_fixture = steps
        .iter()
        .find(|step| step.id.as_str() == "acceptance.fixture-acacia-cli")
        .expect("acceptance tier must provision its full Acacia CLI");
    assert_eq!(
        cli_fixture.args,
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
        ]
    );
    let test_worker = steps
        .iter()
        .find(|step| step.id.as_str() == "acceptance.fixture-test-worker")
        .unwrap();
    assert_eq!(
        test_worker.args,
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--target-dir",
            "target/acacia-dev/acceptance-producer",
            "--",
            "acceptance-test-worker",
        ]
    );
    let wasm_bindgen = steps
        .iter()
        .find(|step| step.id.as_str() == "acceptance.fixture-wasm-bindgen")
        .unwrap();
    assert_eq!(
        wasm_bindgen.args,
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--target-dir",
            "target/acacia-dev/acceptance-producer",
            "--",
            "acceptance-wasm-bindgen",
        ]
    );
    let target_device_runner = steps
        .iter()
        .find(|step| step.id.as_str() == "acceptance.fixture-target-device-runner")
        .unwrap();
    assert_eq!(
        target_device_runner.args,
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--target-dir",
            "target/acacia-dev/acceptance-producer",
            "--",
            "acceptance-target-device-runner",
        ]
    );
    for (fixture_id, probe, host) in [
        (
            "acceptance.fixture-target-runtime-ios",
            TargetRuntimeProbe::Ios,
            HostPlatform::MacOsAarch64,
        ),
        (
            "acceptance.fixture-target-runtime-android",
            TargetRuntimeProbe::Android,
            HostPlatform::UnixDesktop,
        ),
    ] {
        let fixture = steps
            .iter()
            .find(|step| step.id.as_str() == fixture_id)
            .unwrap_or_else(|| panic!("acceptance tier must provision `{fixture_id}`"));
        assert_eq!(
            fixture.args,
            vec![
                "run",
                "-p",
                "acacia-dev",
                "--target-dir",
                "target/acacia-dev/acceptance-producer",
                "--",
                "acceptance-target-runtime-probe",
                probe.name(),
                ACCEPTANCE_ACACIA_CLI,
                IMPORT_FIXTURE_WORKER,
            ]
        );
        assert_eq!(
            fixture
                .produced_artifacts
                .iter()
                .map(|artifact| (artifact.path, artifact.kind))
                .collect::<Vec<_>>(),
            vec![
                (probe.package(), crate::verify::ArtifactKind::File),
                (probe.executable(), crate::verify::ArtifactKind::File),
            ]
        );
        assert_eq!(
            required_paths(fixture),
            vec![ACCEPTANCE_ACACIA_CLI, IMPORT_FIXTURE_WORKER]
        );
        assert_eq!(fixture.kind, StepKind::HostRequired(host));
        assert!(
            fixture.configuration_error().is_none(),
            "{fixture_id}: {:?}",
            fixture.configuration_error()
        );
    }

    let contract = steps
        .iter()
        .find(|step| step.id.as_str() == "acceptance.feature-contract")
        .expect("acceptance tier must lint its Gherkin contract");
    assert_eq!(
        contract.args,
        vec![
            "nextest",
            "run",
            "-p",
            "acacia-acceptance",
            "--test",
            "feature_contract",
        ]
    );
    assert_eq!(
        contract.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    let EvidencePolicy::LibtestTarget(contract_evidence) = &contract.evidence_policy else {
        panic!("acceptance feature contract must use exact libtest evidence");
    };
    assert_eq!(contract_evidence.required_suites.len(), 1);
    assert_eq!(
        contract_evidence.required_suites[0].target,
        CargoTestTarget::IntegrationTest("feature_contract")
    );
    assert!(contract_evidence.required_suites[0].applies_to_current_host());
    let runners = acceptance_runners(&steps);
    assert_eq!(runners.len(), AcceptancePartition::ALL.len());
    let observed_partitions = runners
        .iter()
        .map(|step| {
            let EvidencePolicy::AcceptanceArtifact(artifact) = &step.evidence_policy else {
                panic!("{} must inspect acceptance evidence", step.id.as_str());
            };
            artifact.partition
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(
        observed_partitions,
        AcceptancePartition::ALL.into_iter().collect()
    );

    let mut paths = BTreeSet::new();
    for step in &runners {
        assert_eq!(step.program, "cargo");
        assert_eq!(
            step.args,
            vec!["test", "-p", "acacia-acceptance", "--test", "acceptance"]
        );
        let EvidencePolicy::AcceptanceArtifact(artifact) = &step.evidence_policy else {
            unreachable!();
        };
        let host = if artifact.partition == AcceptancePartition::Ios {
            HostPlatform::MacOsAarch64
        } else {
            HostPlatform::UnixDesktop
        };
        assert_eq!(step.kind, StepKind::HostRequired(host));
        assert!(
            paths.insert(artifact.path),
            "duplicate path {}",
            artifact.path
        );
        assert_eq!(step.evidence_artifacts.len(), 1);
        assert_eq!(step.evidence_artifacts[0].path, artifact.path);
        assert!(step
            .workspace_env
            .contains(&("ACACIA_ACCEPTANCE_EVIDENCE", artifact.path)));
        assert!(step
            .env
            .contains(&("ACACIA_ACCEPTANCE_AUTOMATION", "automated")));
        assert!(step.env.contains(&(
            "ACACIA_ACCEPTANCE_ENVIRONMENT",
            artifact.partition.environment()
        )));
        assert!(
            step.configuration_error().is_none(),
            "{}: {:?}",
            step.id.as_str(),
            step.configuration_error()
        );
    }

    let catalog = steps
        .last()
        .expect("acceptance tier must end with complete catalog qualification");
    assert_eq!(catalog.id.as_str(), "acceptance.complete-catalog");
    assert_eq!(
        catalog.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    assert!(catalog.no_cache);
    let EvidencePolicy::AcceptanceCatalog(policy) = &catalog.evidence_policy else {
        panic!("complete catalog must use exact aggregate acceptance evidence");
    };
    assert_eq!(policy.paths, ACCEPTANCE_CATALOG_PATHS);
    assert_eq!(required_paths(catalog), ACCEPTANCE_CATALOG_PATHS);
    let mut expected_args = vec!["run", "-p", "acacia-dev", "--", "acceptance-catalog"];
    expected_args.extend(ACCEPTANCE_CATALOG_PATHS);
    assert_eq!(catalog.args, expected_args);
    assert!(
        catalog.configuration_error().is_none(),
        "{:?}",
        catalog.configuration_error()
    );

    assert_eq!(VerifyTier::Acceptance.steps(), steps);
    let expected_ids = runners
        .iter()
        .map(|step| step.id.as_str())
        .collect::<BTreeSet<_>>();
    let expected_headless_ids = runners
        .iter()
        .filter(|step| !step.requires_target_device())
        .map(|step| step.id.as_str())
        .collect::<BTreeSet<_>>();
    let headless_steps = headless_validation_steps();
    assert_eq!(
        headless_steps
            .iter()
            .filter(|step| step.id.as_str().starts_with(RUNNER_PREFIX))
            .map(|step| step.id.as_str())
            .collect::<BTreeSet<_>>(),
        expected_headless_ids
    );
    assert!(!headless_steps
        .iter()
        .any(|step| step.id.as_str() == "acceptance.complete-catalog"));

    let all_steps = VerifyTier::AllAvailable.steps();
    assert_eq!(
        all_steps
            .iter()
            .filter(|step| step.id.as_str().starts_with(RUNNER_PREFIX))
            .map(|step| step.id.as_str())
            .collect::<BTreeSet<_>>(),
        expected_ids
    );
    assert!(all_steps
        .iter()
        .any(|step| step.id.as_str() == "acceptance.complete-catalog"));
}

#[test]
fn acceptance_partitions_bind_only_the_artifacts_and_capabilities_they_consume() {
    let steps = acceptance_steps();
    let runners = acceptance_runners(&steps);
    let by_partition = runners
        .into_iter()
        .map(|step| {
            let EvidencePolicy::AcceptanceArtifact(artifact) = &step.evidence_policy else {
                unreachable!();
            };
            (artifact.partition, step)
        })
        .collect::<BTreeMap<_, _>>();

    let expectations = [
        (
            AcceptancePartition::Headless,
            vec![
                ACCEPTANCE_ACACIA_CLI,
                IMPORT_FIXTURE_WORKER,
                ACCEPTANCE_TEST_WORKER,
            ],
            BTreeSet::from([
                "ACACIA_REQUIRE_BARE_TOOLCHAIN",
                "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT",
                "ACACIA_REQUIRE_NATIVE_FFI",
            ]),
        ),
        (AcceptancePartition::Network, vec![], BTreeSet::new()),
        (
            AcceptancePartition::Editor,
            vec![
                ACCEPTANCE_ACACIA_CLI,
                IMPORT_FIXTURE_WORKER,
                ACCEPTANCE_EDITOR_UI_DRIVER,
            ],
            BTreeSet::from([
                "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT",
                "ACACIA_REQUIRE_UNIX_EDITOR_HOST",
            ]),
        ),
        (
            AcceptancePartition::Gpu,
            vec![ACCEPTANCE_TEST_WORKER],
            BTreeSet::from([
                "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT",
                "ACACIA_REQUIRE_GPU",
            ]),
        ),
        (
            AcceptancePartition::Managed,
            vec![ACCEPTANCE_TEST_WORKER],
            BTreeSet::from([
                "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT",
                "ACACIA_REQUIRE_DOTNET",
                "ACACIA_REQUIRE_NATIVE_FFI",
            ]),
        ),
        (
            AcceptancePartition::AndroidArm64,
            vec![ACCEPTANCE_TEST_WORKER, IMPORT_FIXTURE_WORKER],
            BTreeSet::from([
                "ACACIA_REQUIRE_ANDROID_TOOLCHAIN",
                "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT",
            ]),
        ),
        (
            AcceptancePartition::WebWasm32,
            vec![
                ACCEPTANCE_TEST_WORKER,
                IMPORT_FIXTURE_WORKER,
                ACCEPTANCE_WASM_BINDGEN,
            ],
            BTreeSet::from([
                "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT",
                "ACACIA_REQUIRE_WEB_TOOLCHAIN",
            ]),
        ),
        (
            AcceptancePartition::Windows,
            vec![],
            BTreeSet::from([
                "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT",
                "ACACIA_REQUIRE_TARGET_DEVICE",
            ]),
        ),
        (
            AcceptancePartition::Ios,
            target_runtime_paths(TargetRuntimeProbe::Ios),
            BTreeSet::from([
                "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT",
                "ACACIA_REQUIRE_TARGET_DEVICE",
            ]),
        ),
        (
            AcceptancePartition::Android,
            target_runtime_paths(TargetRuntimeProbe::Android),
            BTreeSet::from([
                "ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT",
                "ACACIA_REQUIRE_TARGET_DEVICE",
            ]),
        ),
    ];
    for (partition, artifacts, capabilities) in expectations {
        let step = by_partition[&partition];
        assert_eq!(required_paths(step), artifacts, "{}", partition.selector());
        assert_eq!(
            capability_environment(step),
            capabilities,
            "{}",
            partition.selector()
        );
    }
    for (partition, probe) in [
        (AcceptancePartition::Ios, TargetRuntimeProbe::Ios),
        (AcceptancePartition::Android, TargetRuntimeProbe::Android),
    ] {
        let environment = &by_partition[&partition].workspace_env;
        for binding in [
            (
                "ACACIA_ACCEPTANCE_TARGET_DEVICE_RUNNER_PATH",
                ACCEPTANCE_TARGET_DEVICE_RUNNER,
            ),
            ("ACACIA_ACCEPTANCE_TARGET_RUNTIME_PACKAGE_PATH", probe.package()),
            (
                "ACACIA_ACCEPTANCE_TARGET_RUNTIME_EXECUTABLE_PATH",
                probe.executable(),
            ),
        ] {
            assert!(environment.contains(&binding), "{}: {binding:?}", partition.selector());
        }
    }
}

fn target_runtime_paths(probe: TargetRuntimeProbe) -> Vec<&'static str> {
    vec![
        ACCEPTANCE_TARGET_DEVICE_RUNNER,
        probe.package(),
        probe.executable(),
    ]
}

#[test]
fn acceptance_gate_cannot_inherit_external_execution_selection() {
    for step in acceptance_runners(&acceptance_steps()) {
        let EvidencePolicy::AcceptanceArtifact(artifact) = &step.evidence_policy else {
            unreachable!();
        };
        assert_eq!(
            step.env
                .iter()
                .find(|(key, _)| *key == "ACACIA_ACCEPTANCE_AUTOMATION"),
            Some(&("ACACIA_ACCEPTANCE_AUTOMATION", "automated")),
            "{} automation",
            artifact.partition.selector()
        );
        assert_eq!(
            step.env
                .iter()
                .find(|(key, _)| *key == "ACACIA_ACCEPTANCE_ENVIRONMENT"),
            Some(&(
                "ACACIA_ACCEPTANCE_ENVIRONMENT",
                artifact.partition.environment()
            )),
            "{} environment",
            artifact.partition.selector()
        );
        match artifact.partition.platform_target() {
            Some(target) => {
                assert_eq!(
                    step.env
                        .iter()
                        .find(|(key, _)| *key == "ACACIA_ACCEPTANCE_TARGET"),
                    Some(&("ACACIA_ACCEPTANCE_TARGET", target))
                );
                assert!(!step.removed_env.contains(&"ACACIA_ACCEPTANCE_TARGET"));
            }
            None => {
                assert!(step
                    .env
                    .iter()
                    .all(|(key, _)| *key != "ACACIA_ACCEPTANCE_TARGET"));
                assert_eq!(
                    step.removed_env,
                    vec!["CARGO_BUILD_TARGET", "ACACIA_ACCEPTANCE_TARGET"]
                );
            }
        }
    }
}

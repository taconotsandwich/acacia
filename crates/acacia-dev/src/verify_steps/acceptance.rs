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
            "full,acacia-editor-cli/import-worker-fixtures",
        ],
    )
    .with_artifact_evidence()
    .producing_workspace_executable(ACCEPTANCE_ACACIA_CLI)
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
    .producing_workspace_executable(ACCEPTANCE_EDITOR_UI_DRIVER)
    .requiring_host(HostPlatform::UnixDesktop)
    .with_timeout(Duration::from_secs(600))
}

fn with_acceptance_executables(step: Step) -> Step {
    step.with_workspace_env("ACACIA_ACCEPTANCE_ACACIA_PATH", ACCEPTANCE_ACACIA_CLI)
        .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)
        .with_workspace_env(
            "ACACIA_ACCEPTANCE_EDITOR_UI_DRIVER_PATH",
            ACCEPTANCE_EDITOR_UI_DRIVER,
        )
        .requiring_workspace_executable(ACCEPTANCE_ACACIA_CLI)
        .requiring_workspace_executable(IMPORT_FIXTURE_WORKER)
        .requiring_workspace_executable(ACCEPTANCE_EDITOR_UI_DRIVER)
}

pub(crate) fn acceptance_steps() -> Vec<Step> {
    vec![
        import_fixture_worker_step(),
        acceptance_cli_step(),
        acceptance_editor_ui_driver_step(),
        libtest_step(
            "acceptance.feature-contract",
            "acceptance feature contract tests",
            vec![
                "test",
                "-p",
                "acacia-acceptance",
                "--test",
                "feature_contract",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-acceptance",
                CargoTestTarget::IntegrationTest("feature_contract"),
                vec![
                    "checked_in_features_satisfy_closed_schema_and_exact_step_matches",
                    "checked_in_automated_partitions_exactly_cover_the_approved_corpus",
                ],
                7,
            )
            .with_passed_inventory_digest(
                "ea01d1d7b3a10b5e0e2b40718483711a93076175646d9dda305f6dc7be52787a",
            )],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(600)),
        with_acceptance_executables(
            Step::command(
                "acceptance.automated-headless-scenarios",
                "acceptance scenarios",
                "cargo",
                vec!["test", "-p", "acacia-acceptance", "--test", "acceptance"],
            )
            .with_evidence(EvidencePolicy::acceptance_artifact(
                "target/acacia-dev/evidence/acceptance.ndjson",
            ))
            .with_env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")
            .with_env("ACACIA_ACCEPTANCE_ENVIRONMENT", "headless")
            .with_workspace_env(
                "ACACIA_ACCEPTANCE_EVIDENCE",
                "target/acacia-dev/evidence/acceptance.ndjson",
            )
            .producing_workspace_evidence("target/acacia-dev/evidence/acceptance.ndjson")
            .requiring_host(HostPlatform::UnixDesktop)
            .with_timeout(Duration::from_secs(600)),
        ),
    ]
}

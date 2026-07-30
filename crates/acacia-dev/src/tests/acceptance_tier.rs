#[test]
fn acceptance_tier_runs_automated_headless_scenarios_from_environment_selection() {
    let steps = acceptance_steps();
    assert_eq!(steps.len(), 5);
    for fixture_id in [
        "import.fixture-worker",
        "acceptance.fixture-acacia-cli",
        "acceptance.fixture-editor-ui-driver",
    ] {
        let fixture = steps
            .iter()
            .find(|step| step.id.as_str() == fixture_id)
            .unwrap_or_else(|| panic!("acceptance tier must provision `{fixture_id}`"));
        assert_eq!(fixture.produced_artifacts.len(), 1);
        assert_eq!(
            fixture.produced_artifacts[0].kind,
            crate::verify::ArtifactKind::Executable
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
            "full,acacia-editor-cli/import-worker-fixtures",
        ]
    );
    let contract = steps
        .iter()
        .find(|step| step.id.as_str() == "acceptance.feature-contract")
        .expect("acceptance tier must lint its Gherkin contract");
    assert_eq!(
        contract.args,
        vec![
            "test",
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
    let contract_outcome = contract_evidence.required_suites[0]
        .current_outcome()
        .expect("acceptance feature contract must cover the current host");
    assert_eq!(
        contract_outcome.required_tests,
        vec![
            "checked_in_features_satisfy_closed_schema_and_exact_step_matches",
            "checked_in_automated_partitions_exactly_cover_the_approved_corpus",
        ]
    );
    assert_eq!(contract_outcome.expected_executed, 7);
    assert_eq!(
        contract_outcome.passed_inventory_digest,
        Some("ea01d1d7b3a10b5e0e2b40718483711a93076175646d9dda305f6dc7be52787a")
    );
    assert_eq!(contract.timeout, Duration::from_secs(600));
    let step = steps
        .iter()
        .find(|step| step.id.as_str() == "acceptance.automated-headless-scenarios")
        .expect("acceptance tier must execute the automated headless partition");
    assert_eq!(step.program, "cargo");
    assert_eq!(step.kind, StepKind::HostRequired(HostPlatform::UnixDesktop));
    assert_eq!(
        step.args,
        vec!["test", "-p", "acacia-acceptance", "--test", "acceptance"]
    );
    let EvidencePolicy::AcceptanceArtifact(artifact) = &step.evidence_policy else {
        panic!("acceptance scenarios must inspect canonical acceptance evidence");
    };
    assert_eq!(
        artifact.path,
        "target/acacia-dev/evidence/acceptance.ndjson"
    );
    assert!(step
        .env
        .contains(&("ACACIA_ACCEPTANCE_AUTOMATION", "automated")));
    assert!(step
        .env
        .contains(&("ACACIA_ACCEPTANCE_ENVIRONMENT", "headless")));
    assert!(step.workspace_env.contains(&(
        "ACACIA_ACCEPTANCE_EVIDENCE",
        "target/acacia-dev/evidence/acceptance.ndjson"
    )));
    assert!(step
        .workspace_env
        .contains(&("ACACIA_ACCEPTANCE_ACACIA_PATH", ACCEPTANCE_ACACIA_CLI)));
    assert!(step
        .workspace_env
        .contains(&("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER)));
    assert!(step.workspace_env.contains(&(
        "ACACIA_ACCEPTANCE_EDITOR_UI_DRIVER_PATH",
        ACCEPTANCE_EDITOR_UI_DRIVER
    )));
    assert!(step.produced_artifacts.is_empty());
    assert_eq!(step.evidence_artifacts.len(), 1);
    assert_eq!(step.required_artifacts.len(), 3);
    assert_eq!(
        step.evidence_artifacts[0].path,
        "target/acacia-dev/evidence/acceptance.ndjson"
    );
    assert_eq!(step.timeout, Duration::from_secs(600));
    assert_eq!(VerifyTier::Acceptance.steps(), acceptance_steps());
    assert!(headless_validation_steps()
        .iter()
        .any(|candidate| candidate.args == step.args));
    for tier in [VerifyTier::Mac, VerifyTier::Linux, VerifyTier::AllAvailable] {
        assert!(
            tier.steps()
                .iter()
                .any(|candidate| candidate.args == step.args),
            "{tier:?} aggregate should inherit the acceptance step"
        );
    }
}

#[test]
fn acceptance_gate_cannot_inherit_external_execution_selection() {
    let step = acceptance_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "acceptance.automated-headless-scenarios")
        .unwrap();

    assert_eq!(
        step.env
            .iter()
            .find(|(key, _)| *key == "ACACIA_ACCEPTANCE_AUTOMATION"),
        Some(&("ACACIA_ACCEPTANCE_AUTOMATION", "automated")),
        "the command environment must replace any inherited automation override"
    );
    assert_eq!(
        step.env
            .iter()
            .find(|(key, _)| *key == "ACACIA_ACCEPTANCE_ENVIRONMENT"),
        Some(&("ACACIA_ACCEPTANCE_ENVIRONMENT", "headless")),
        "the command environment must replace any inherited environment override"
    );
}

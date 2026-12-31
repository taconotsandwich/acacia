use acacia_test::{SourceLocation, TestDescriptor, TestLanguage, TestOptions, TestResult, TestStatus};
use acacia_validation::{
    EvidenceDefinitionId, MutationId, NegativeControl, NegativeControlId, Oracle, OracleClass, OracleId,
    OracleIndependence, OracleStrength, RequiredEvidence, Requirement, RequirementInventory, SourceAuthority,
    SourceDisposition, SourceProvenance, SourceUse, VerificationBoundary,
};

use super::*;

fn provenance() -> SourceProvenance {
    SourceProvenance {
        origin: "project".to_owned(),
        revision: "fixture".to_owned(),
        document: "contracts.json".to_owned(),
        locator: "movement".to_owned(),
        authority: SourceAuthority::RepositoryContract,
        source_use: SourceUse::Normative,
        disposition: SourceDisposition::Accepted,
    }
}

fn requirement(id: &str, criticality: RequirementCriticality) -> Requirement {
    let oracle_id = OracleId::parse(format!("{id}.oracle")).unwrap();
    Requirement {
        id: RequirementId::parse(id).unwrap(),
        statement: format!("{id} behaves as specified"),
        criticality,
        sources: vec![provenance()],
        oracles: vec![Oracle {
            id: oracle_id.clone(),
            class: OracleClass::Scenario,
            independence: OracleIndependence::IndependentlyDerived,
            strength: OracleStrength::Independent,
            boundary: VerificationBoundary::CrossProcess,
            description: "exercise authored behavior".to_owned(),
        }],
        evidence: vec![RequiredEvidence {
            id: EvidenceDefinitionId::parse(format!("{id}.evidence")).unwrap(),
            oracle_id: oracle_id.clone(),
            environment: "project test host".to_owned(),
            required: true,
        }],
        negative_controls: vec![NegativeControl {
            id: NegativeControlId::parse(format!("{id}.negative")).unwrap(),
            oracle_id,
            mutation_id: MutationId::parse(format!("{id}.mutation")).unwrap(),
            mutation: "disable movement".to_owned(),
            expected_detection: "movement assertion fails".to_owned(),
        }],
    }
}

fn catalog() -> ValidationCatalog {
    let requirements = vec![
        requirement("game.movement.walk", RequirementCriticality::Required),
        requirement("game.movement.stop", RequirementCriticality::Critical),
        requirement("game.movement.animation", RequirementCriticality::Advisory),
    ];
    ValidationCatalog {
        scope: "player movement".to_owned(),
        completeness: CatalogCompleteness::Complete {
            inventory: RequirementInventory {
                provenance: provenance(),
                expected_requirement_ids: requirements.iter().map(|requirement| requirement.id.clone()).collect(),
            },
        },
        requirements,
    }
}

fn case(id: &str, status: TestStatus, covers: &[&str]) -> TestResult {
    TestResult {
        descriptor: TestDescriptor {
            id: id.to_owned(),
            name: id.to_owned(),
            language: TestLanguage::Rust,
            source: SourceLocation {
                file: "tests/movement.rs".to_owned(),
                line: 1,
            },
            options: TestOptions::default(),
            covers: covers.iter().map(|claim| (*claim).to_owned()).collect(),
            parameters: Vec::new(),
        },
        status,
        frames: 1,
        fixed_ticks: 0,
        elapsed_ms: 1,
        failures: Vec::new(),
        observations: Vec::new(),
        measurements: Vec::new(),
        artifacts: Vec::new(),
        logs: Vec::new(),
    }
}

fn report(results: Vec<TestResult>) -> TestRunReport {
    TestRunReport {
        run_id: "run".to_owned(),
        discovered: 10,
        results,
        artifact_root: "results".into(),
        contract_coverage: None,
    }
}

#[test]
fn required_coverage_counts_only_passing_executed_cases() {
    let catalog = catalog();
    let report = report(vec![
        case("walk", TestStatus::Passed, &["game.movement.walk"]),
        case("stop", TestStatus::Failed, &["game.movement.stop"]),
        case("stop-canceled", TestStatus::Canceled, &["game.movement.stop"]),
    ]);
    let coverage = contract_coverage(&report, &catalog).unwrap();
    assert_eq!(
        coverage
            .uncovered_required()
            .iter()
            .map(|id| id.as_str())
            .collect::<Vec<_>>(),
        ["game.movement.stop"]
    );
    assert!(coverage.require_coverage().is_err());
    assert_eq!(coverage.catalog_digest, catalog.digest().unwrap().to_string());
    let stop = coverage
        .requirements
        .iter()
        .find(|entry| entry.requirement_id.as_str() == "game.movement.stop")
        .unwrap();
    assert_eq!(stop.unsuccessful_cases, ["stop", "stop-canceled"]);
}

#[test]
fn passing_claims_cover_required_and_critical_without_requiring_advisory() {
    let coverage = contract_coverage(
        &report(vec![case(
            "movement",
            TestStatus::Passed,
            &["game.movement.walk", "game.movement.stop"],
        )]),
        &catalog(),
    )
    .unwrap();
    coverage.require_coverage().unwrap();
    let advisory = coverage
        .requirements
        .iter()
        .find(|entry| entry.requirement_id.as_str() == "game.movement.animation")
        .unwrap();
    assert!(advisory.passing_cases.is_empty());
}

#[test]
fn unknown_claims_fail_the_gate_even_when_the_case_failed() {
    let coverage = contract_coverage(
        &report(vec![
            case(
                "movement",
                TestStatus::Passed,
                &["game.movement.walk", "game.movement.stop"],
            ),
            case("typo", TestStatus::Failed, &["game.movement.stpo"]),
        ]),
        &catalog(),
    )
    .unwrap();
    assert_eq!(coverage.unknown_claims["game.movement.stpo"], ["typo"]);
    assert!(
        coverage
            .require_coverage()
            .unwrap_err()
            .message
            .contains("game.movement.stpo")
    );
}

#[test]
fn passing_status_with_recorded_failures_cannot_supply_contract_evidence() {
    let mut result = case(
        "movement",
        TestStatus::Passed,
        &["game.movement.walk", "game.movement.stop"],
    );
    result
        .failures
        .push(TestFailure::new(FailureKind::Teardown, "destroy callback failed"));
    let coverage = contract_coverage(&report(vec![result]), &catalog()).unwrap();
    assert_eq!(coverage.uncovered_required().len(), 2);
}

#[test]
fn unmet_coverage_fails_the_run_and_junit_when_every_executed_case_passed() {
    let mut report = report(vec![case("walk", TestStatus::Passed, &["game.movement.walk"])]);
    report.contract_coverage = Some(contract_coverage(&report, &catalog()).unwrap());
    assert!(!report.passed());
    let directory = tempfile::tempdir().unwrap();
    let junit = directory.path().join("results.xml");
    crate::write_junit(&report, &junit).unwrap();
    let xml = std::fs::read_to_string(junit).unwrap();
    assert!(xml.contains("tests=\"2\" failures=\"1\""));
    assert!(xml.contains("name=\"required-contract-coverage\""));
    assert!(xml.contains("game.movement.stop"));
}

#[test]
fn invalid_catalog_emits_terminal_failure_before_building_a_project() {
    let project = tempfile::tempdir().unwrap();
    let mut invalid = catalog();
    invalid.requirements[0].sources.clear();
    std::fs::write(
        project.path().join("contracts.json"),
        serde_json::to_vec(&invalid).unwrap(),
    )
    .unwrap();
    let settings = project.path().join("settings/project");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("testing.acaciadata"), "contracts = \"contracts.json\"\n").unwrap();
    let request = crate::TestRunRequest::new(project.path());
    let runner = crate::TestRunner::with_builder(|_, _, _| panic!("invalid catalog must fail before build"));
    let mut events = Vec::new();
    let failure = runner.run(&request, |event| events.push(event)).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Setup);
    assert!(failure.message.contains("invalid contract catalog"));
    let [
        acacia_test::TestEvent::RunStarted { run_id },
        acacia_test::TestEvent::RunFailed {
            run_id: failed_run,
            failure: terminal,
        },
    ] = events.as_slice()
    else {
        panic!("unexpected events: {events:?}");
    };
    assert_eq!(run_id, failed_run);
    assert_eq!(terminal, &failure);
    assert!(!runner.cancel(run_id));
}

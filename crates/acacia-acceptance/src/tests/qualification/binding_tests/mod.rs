use std::{fs, path::Path};

use acacia_validation::ValidationOutcome;

use super::test_support::{
    TEST_REVISION, TempRepository, approved_catalog, automated, automated_report,
    catalog_with_statuses, envelope_for_reviewed, feature_snapshot, fixtures, reviewed_corpus,
    scenario,
};
use super::{AcceptanceEvidenceSubmission, qualify_acceptance_report, qualify_acceptance_reports};
use crate::{
    AcceptanceEnvironment, ExecutionPartition, FeatureCorpusSnapshot, ScenarioCatalog,
    ScenarioEvidenceCollector, ScenarioMetadata, ScenarioOutcome, ScenarioReviewStatus,
    checked_in_scenario_catalog, contract::TestAuthorityScenario, fixture::fixture_content_digest,
    review_feature_corpus,
};

#[test]
fn fixed_test_authority_rejects_an_empty_approval_gate() {
    let error = ScenarioCatalog::from_test_authority(&[]).unwrap_err();
    assert!(error.contains("must not be empty"));
}

#[test]
fn approved_and_disputed_rows_coexist_without_fake_passing_or_cross_blocking() {
    let repository = TempRepository::new();
    let approved = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let disputed = scenario(&repository, TestAuthorityScenario::HeadlessB);
    let catalog = catalog_with_statuses(
        &repository,
        &[(
            TestAuthorityScenario::HeadlessB,
            ScenarioReviewStatus::Disputed,
        )],
    );
    let reviewed = catalog
        .review_for_tests(repository.root(), feature_snapshot(&repository))
        .unwrap();
    let partition =
        ExecutionPartition::from_reviewed(&reviewed, automated(AcceptanceEnvironment::Headless))
            .unwrap();
    assert_eq!(
        partition.scenario_ids(),
        &std::collections::BTreeSet::from([approved.scenario_id.to_string()])
    );
    assert!(
        !partition
            .scenario_ids()
            .contains(disputed.scenario_id.as_str())
    );

    let capability_plan = crate::plan_runner_capability_environment(
        reviewed.metadata(),
        &partition,
        &crate::CapabilityProbeRegistry::default(),
    )
    .unwrap();
    let collector = ScenarioEvidenceCollector::new(
        &reviewed,
        fixtures(reviewed.metadata()),
        partition,
        capability_plan,
    )
    .unwrap();
    let collector_report = collector
        .finish()
        .expect("an unfinished run must still produce its exact reviewed target inventory");
    assert_eq!(collector_report.scenarios().len(), 2);
    let approved_record = collector_report
        .scenarios()
        .iter()
        .find(|record| record.execution_id().scenario_id() == &approved.scenario_id)
        .expect("the approved row remains in the full target report");
    let disputed_record = collector_report
        .scenarios()
        .iter()
        .find(|record| record.execution_id().scenario_id() == &disputed.scenario_id)
        .expect("the disputed row remains in the full target report");
    assert_eq!(approved_record.outcome(), ScenarioOutcome::Failed);
    assert_eq!(disputed_record.outcome(), ScenarioOutcome::Disputed);
    assert_eq!(collector_report.run_failures().len(), 1);
    assert_eq!(
        collector_report.run_failures()[0].code().as_str(),
        "cucumber.finished.missing"
    );
    assert!(!collector_report.is_success());

    let resolved = fixtures(reviewed.metadata());
    let evidence =
        envelope_for_reviewed(&reviewed, &resolved, collector_report, "mixed-review-run");
    let aggregate = qualify_acceptance_reports(
        &reviewed,
        &resolved,
        vec![AcceptanceEvidenceSubmission {
            envelope: evidence.envelope,
            authority: evidence.authority,
            evidence_locator: "mixed-review.evidence".to_owned(),
        }],
        Vec::new(),
        TEST_REVISION,
    )
    .unwrap();
    assert_eq!(aggregate.outcome(), ValidationOutcome::Failed);
    assert!(!aggregate.qualifies_scope());
    assert_eq!(
        aggregate.disputed_scenario_ids(),
        &[disputed.scenario_id.to_string()]
    );
}

#[test]
fn checked_in_approved_catalog_reviews_to_the_exact_execution_partition() {
    let repository_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let snapshot =
        FeatureCorpusSnapshot::capture(repository_root.join(super::INVENTORY_DOCUMENT)).unwrap();

    let reviewed = review_feature_corpus(&repository_root, snapshot).unwrap();
    let catalog = checked_in_scenario_catalog();
    assert_eq!(catalog.entries().len(), 57);
    for entry in catalog.entries() {
        assert_eq!(entry.review_status(), ScenarioReviewStatus::Approved);
        assert!(entry.reviewed_source_digest().is_some());
    }
    let target = automated(AcceptanceEnvironment::Headless);
    let partition = ExecutionPartition::from_reviewed(&reviewed, target).unwrap();
    assert_eq!(partition.target(), target);
    let expected_scenarios = reviewed
        .metadata()
        .iter()
        .filter(|scenario| target.matches(scenario))
        .map(|scenario| scenario.scenario_id.to_string())
        .collect::<std::collections::BTreeSet<_>>();
    let expected_executions = reviewed
        .metadata()
        .iter()
        .filter(|scenario| target.matches(scenario))
        .flat_map(ScenarioMetadata::execution_ids)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(partition.scenario_ids(), &expected_scenarios);
    assert_eq!(partition.execution_ids(), &expected_executions);
}

#[test]
fn review_rejects_an_empty_or_partial_closed_catalog_inventory() {
    let empty = TempRepository::new();
    let empty_error =
        FeatureCorpusSnapshot::capture(empty.root().join(super::INVENTORY_DOCUMENT)).unwrap_err();
    assert!(empty_error.contains("no .feature files"));

    let repository = TempRepository::new();
    let selected = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let _omitted = scenario(&repository, TestAuthorityScenario::HeadlessB);
    let partial =
        FeatureCorpusSnapshot::capture(repository.root().join(&selected.source_path)).unwrap();
    let error = approved_catalog(&repository)
        .review_for_tests(repository.root(), partial)
        .unwrap_err();

    assert!(error.contains("does not exactly match the closed scenario catalog"));
    assert!(error.contains(TestAuthorityScenario::HeadlessB.id()));
}

#[test]
fn review_rejects_feature_sources_without_a_catalog_scenario() {
    let repository = TempRepository::new();
    let _metadata = scenario(&repository, TestAuthorityScenario::HeadlessA);
    fs::write(
        repository
            .root()
            .join(super::INVENTORY_DOCUMENT)
            .join("unreviewed.feature"),
        "Feature: Unreviewed source\n",
    )
    .unwrap();

    let error = approved_catalog(&repository)
        .review_for_tests(repository.root(), feature_snapshot(&repository))
        .unwrap_err();

    assert!(error.contains("sources with no reviewed catalog scenario"));
    assert!(error.contains("unreviewed.feature"));
}

#[test]
fn review_rejects_snapshot_sources_outside_the_trusted_inventory() {
    let trusted = TempRepository::new();
    let external = TempRepository::new();
    let _metadata = scenario(&external, TestAuthorityScenario::HeadlessA);

    let error = approved_catalog(&external)
        .review_for_tests(trusted.root(), feature_snapshot(&external))
        .unwrap_err();

    assert!(error.contains("outside trusted feature inventory"));
}

#[test]
fn review_rejects_repository_sources_outside_the_trusted_inventory() {
    let repository = TempRepository::new();
    let metadata = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let outside = repository.root().join("outside.feature");
    fs::copy(repository.root().join(&metadata.source_path), &outside).unwrap();
    let snapshot = FeatureCorpusSnapshot::capture(outside).unwrap();

    let error = approved_catalog(&repository)
        .review_for_tests(repository.root(), snapshot)
        .unwrap_err();

    assert!(error.contains("outside trusted feature inventory"));
}

#[test]
fn review_rejects_catalog_metadata_drift_before_digest_approval() {
    let repository = TempRepository::new();
    let metadata = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let source = repository.root().join(metadata.source_path);
    let original = fs::read_to_string(&source).unwrap();
    fs::write(
        &source,
        original.replace("@criticality:required", "@criticality:advisory"),
    )
    .unwrap();

    let error = approved_catalog(&repository)
        .review_for_tests(repository.root(), feature_snapshot(&repository))
        .unwrap_err();

    assert!(error.contains("authored qualification metadata"));
    assert!(error.contains("differs from its closed catalog entry"));
}

#[test]
fn review_rejects_approved_source_relocation_inside_the_inventory() {
    let repository = TempRepository::new();
    let metadata = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let original = repository.root().join(metadata.source_path);
    let relocated = repository
        .root()
        .join(super::INVENTORY_DOCUMENT)
        .join("relocated.feature");
    fs::rename(original, relocated).unwrap();

    let error = approved_catalog(&repository)
        .review_for_tests(repository.root(), feature_snapshot(&repository))
        .unwrap_err();

    assert!(error.contains("reviewed source path"));
    assert!(error.contains("relocated.feature"));
}

#[test]
fn immutable_reviewed_snapshot_defeats_same_metadata_step_swaps() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let resolved = fixtures(&metadata);
    let reviewed = reviewed_corpus(&repository);
    let report = automated_report(
        &reviewed,
        &resolved,
        automated(AcceptanceEnvironment::Headless),
    );
    let evidence = envelope_for_reviewed(&reviewed, &resolved, report, "feature-binding-run");
    let source = repository.root().join(&metadata[0].source_path);
    let original = fs::read_to_string(&source).unwrap();
    fs::write(&source, original.replace("Then observed", "Then mutated!")).unwrap();

    let fresh_error = approved_catalog(&repository)
        .review_for_tests(repository.root(), feature_snapshot(&repository))
        .unwrap_err();
    assert!(fresh_error.contains("reviewed source digest"));
    let reviewed_steps = reviewed
        .features()
        .iter()
        .flat_map(|feature| &feature.scenarios)
        .flat_map(|scenario| &scenario.steps)
        .map(|step| step.value.as_str())
        .collect::<Vec<_>>();
    assert!(reviewed_steps.contains(&"observed"));
    assert!(!reviewed_steps.contains(&"mutated!"));
    let execution = reviewed.materialize_for_execution().unwrap();
    let executed_source = fs::read_to_string(
        execution
            .path()
            .join(format!("{}.feature", TestAuthorityScenario::HeadlessA.id())),
    )
    .unwrap();
    assert!(executed_source.contains("Then observed"));
    assert!(!executed_source.contains("Then mutated!"));

    let qualification = qualify_acceptance_report(
        &reviewed,
        &resolved,
        &evidence.envelope,
        &evidence.authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
    .unwrap();
    assert!(qualification.qualifies_scope());
}

#[test]
fn qualification_rejects_permission_only_fixture_identity_mutation() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let original = fixtures(&metadata);
    let reviewed = reviewed_corpus(&repository);
    let report = automated_report(
        &reviewed,
        &original,
        automated(AcceptanceEnvironment::Headless),
    );
    let evidence = envelope_for_reviewed(&reviewed, &original, report, "mode-binding-run");
    let mut changed = original;
    let fixture = changed
        .get_mut(TestAuthorityScenario::HeadlessA.id())
        .unwrap();
    fixture.files[0].permission_mode ^= 0o100;
    fixture.content_digest = fixture_content_digest(&fixture.files);

    let error = qualify_acceptance_report(
        &reviewed,
        &changed,
        &evidence.envelope,
        &evidence.authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
    .expect_err("permission-only fixture drift must invalidate captured evidence");
    let message = error.to_string();
    assert!(
        message.contains(
            "original automated run subject differs from current qualification authority"
        ),
        "{message}"
    );
}

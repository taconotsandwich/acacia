use std::{fs, path::Path};

use super::qualify_acceptance_report;
use super::test_support::{
    approved_catalog, envelope_for_reviewed, feature_snapshot, fixtures, report, reviewed_corpus,
    scenario, scenario_evidence, TempRepository, TEST_REVISION,
};
use crate::{
    checked_in_scenario_catalog, fixture::fixture_content_digest, review_feature_corpus,
    ExecutionClass, FeatureCorpusSnapshot, ScenarioReviewStatus,
};

#[test]
fn checked_in_disputed_catalog_blocks_review_before_any_qualification_api() {
    let repository_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let snapshot =
        FeatureCorpusSnapshot::capture(repository_root.join(super::INVENTORY_DOCUMENT)).unwrap();

    let error = review_feature_corpus(&repository_root, snapshot).unwrap_err();

    let display = error.to_string();
    let catalog = checked_in_scenario_catalog();
    assert_eq!(catalog.entries().len(), 4);
    for entry in catalog.entries() {
        assert_eq!(entry.review_status(), ScenarioReviewStatus::Disputed);
        assert!(display.contains(entry.scenario_id().as_str()));
    }
    assert!(display.contains("remain disputed"));
}

#[test]
fn review_rejects_an_empty_or_partial_closed_catalog_inventory() {
    let empty = TempRepository::new();
    let empty_error =
        FeatureCorpusSnapshot::capture(empty.root().join(super::INVENTORY_DOCUMENT)).unwrap_err();
    assert!(empty_error.contains("no .feature files"));

    let repository = TempRepository::new();
    let selected = scenario(
        &repository,
        "review-selected-001",
        ExecutionClass::Deterministic,
    );
    let _omitted = scenario(
        &repository,
        "review-omitted-001",
        ExecutionClass::Deterministic,
    );
    let partial =
        FeatureCorpusSnapshot::capture(repository.root().join(&selected.source_path)).unwrap();
    let error = approved_catalog(&repository)
        .review_for_tests(repository.root(), partial)
        .unwrap_err();

    assert!(error.contains("does not exactly match the closed scenario catalog"));
    assert!(error.contains("review-omitted-001"));
}

#[test]
fn review_rejects_feature_sources_without_an_approved_scenario() {
    let repository = TempRepository::new();
    let _metadata = scenario(
        &repository,
        "review-bound-source-001",
        ExecutionClass::Deterministic,
    );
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

    assert!(error.contains("sources with no approved catalog scenario"));
    assert!(error.contains("unreviewed.feature"));
}

#[test]
fn review_rejects_snapshot_sources_outside_the_trusted_inventory() {
    let trusted = TempRepository::new();
    let external = TempRepository::new();
    let _metadata = scenario(
        &external,
        "review-external-001",
        ExecutionClass::Deterministic,
    );

    let error = approved_catalog(&external)
        .review_for_tests(trusted.root(), feature_snapshot(&external))
        .unwrap_err();

    assert!(error.contains("outside trusted feature inventory"));
}

#[test]
fn review_rejects_repository_sources_outside_the_trusted_inventory() {
    let repository = TempRepository::new();
    let metadata = scenario(
        &repository,
        "review-wrong-inventory-001",
        ExecutionClass::Deterministic,
    );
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
    let metadata = scenario(
        &repository,
        "review-metadata-drift-001",
        ExecutionClass::Deterministic,
    );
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
    let metadata = scenario(
        &repository,
        "review-relocated-source-001",
        ExecutionClass::Deterministic,
    );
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
    let metadata = vec![scenario(
        &repository,
        "binding-feature-001",
        ExecutionClass::Deterministic,
    )];
    let resolved = fixtures(&metadata);
    let reviewed = reviewed_corpus(&repository);
    let envelope = envelope_for_reviewed(
        &reviewed,
        &metadata,
        &resolved,
        report(vec![scenario_evidence(&metadata[0])]),
        "feature-binding-run",
    );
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

    let qualification = qualify_acceptance_report(
        &reviewed,
        &resolved,
        &envelope,
        TEST_REVISION,
        "evidence.tsv",
    )
    .unwrap();
    assert!(qualification.qualifies_scope());
}

#[test]
fn qualification_rejects_permission_only_fixture_identity_mutation() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(
        &repository,
        "binding-mode-001",
        ExecutionClass::Deterministic,
    )];
    let original = fixtures(&metadata);
    let reviewed = reviewed_corpus(&repository);
    let envelope = envelope_for_reviewed(
        &reviewed,
        &metadata,
        &original,
        report(vec![scenario_evidence(&metadata[0])]),
        "mode-binding-run",
    );
    let mut changed = original;
    let fixture = changed.get_mut("binding-mode-001").unwrap();
    fixture.files[0].permission_mode ^= 0o100;
    fixture.content_digest = fixture_content_digest(&fixture.files);

    let error = qualify_acceptance_report(
        &reviewed,
        &changed,
        &envelope,
        TEST_REVISION,
        "evidence.tsv",
    )
    .expect_err("permission-only fixture drift must invalidate captured evidence");
    assert!(error
        .to_string()
        .contains("fixture inventory differs from resolved fixtures"));
}

use std::fs;

use super::qualify_acceptance_report;
use super::tests::{
    envelope, fixtures, report, scenario, scenario_evidence, TempRepository, TEST_REVISION,
};
use crate::{fixture::fixture_content_digest, ExecutionClass};

#[test]
fn qualification_rejects_same_metadata_same_line_feature_mutation() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(
        &repository,
        "binding-feature-001",
        ExecutionClass::Deterministic,
    )];
    let resolved = fixtures(&metadata);
    let envelope = envelope(
        &repository,
        &metadata,
        &resolved,
        report(vec![scenario_evidence(&metadata[0])]),
        "feature-binding-run",
    );
    let source = repository.root().join(&metadata[0].source_path);
    let original = fs::read_to_string(&source).unwrap();
    fs::write(&source, original.replace("Then observed", "Then mutated!")).unwrap();

    let error = qualify_acceptance_report(
        repository.root(),
        &metadata,
        &resolved,
        &envelope,
        TEST_REVISION,
        "evidence.tsv",
    )
    .expect_err("a step-only feature mutation must invalidate captured evidence");
    assert!(error
        .to_string()
        .contains("feature corpus differs from the trusted repository"));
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
    let envelope = envelope(
        &repository,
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
        repository.root(),
        &metadata,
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

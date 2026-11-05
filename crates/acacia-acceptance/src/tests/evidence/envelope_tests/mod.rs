use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    path::PathBuf,
};

use acacia_validation::{
    EvidenceDigest, GitCommit, NamedDigest, RepositoryState, RunIdentity, RunProvenance,
    RunProvenanceInput, ToolVersion,
};

use super::{
    AutomatedEvidenceEnvelope, AutomatedEvidenceReport, AutomatedRunSubject,
    AutomatedScenarioEvidenceRecord, ScenarioArtifactSet,
    outcome::{CompletedScenarioEvidence, ScenarioOutcomeEvidence},
    outcome_tests,
};
use crate::{
    AcceptanceEnvironment, AutomationMode, ExecutionTarget, FixtureFileIdentity, FixtureIdentity,
    FixtureSourceKind, GherkinScenarioId, InstalledAdapterReport, InstalledClockControl,
    InstalledRandomnessControl, ScenarioAdapter, ScenarioReviewStatus,
    fixture::fixture_content_digest, fixture_inventory_digest,
};

fn subject(target: ExecutionTarget) -> AutomatedRunSubject {
    let fixture_digest = fixture_inventory_digest(&BTreeMap::from([(
        "runtime-envelope-001".to_owned(),
        fixture(),
    )]))
    .unwrap();
    AutomatedRunSubject::new(
        target,
        EvidenceDigest::from_bytes(b"runner"),
        EvidenceDigest::from_bytes(b"test reviewed feature corpus"),
        fixture_digest,
        "1111111111111111111111111111111111111111",
    )
}

fn fixture() -> FixtureIdentity {
    let contents = b"[project]\nname = \"envelope-tests\"\n".to_vec();
    let files = vec![FixtureFileIdentity {
        relative_path: "acacia.toml".to_owned(),
        permission_mode: 0o644,
        byte_length: u64::try_from(contents.len()).unwrap(),
        content_digest: EvidenceDigest::from_bytes(&contents),
        contents,
    }];
    FixtureIdentity {
        name: "envelope-tests".to_owned(),
        source_kind: FixtureSourceKind::Local,
        source_path: PathBuf::from("/fixtures/envelope-tests"),
        content_digest: fixture_content_digest(&files),
        files,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FixtureOutcome {
    Passed,
    Failed,
}

fn report(target: ExecutionTarget, fixture_outcome: FixtureOutcome) -> AutomatedEvidenceReport {
    let mut metadata = outcome_tests::metadata();
    metadata.scenario_id = GherkinScenarioId::parse("runtime-envelope-001").unwrap();
    metadata.scenario = "Canonical automated envelope".to_owned();
    metadata.automation = target.automation();
    metadata.environment = target.environment();
    metadata.platform_target = target.platform_target();
    metadata.adapters.insert(ScenarioAdapter::RuntimePlay);
    let policy = outcome_tests::policy();
    let authority = outcome_tests::authority(&metadata, &policy, ScenarioReviewStatus::Approved);
    let mut completed = outcome_tests::completed(vec![outcome_tests::typed_observation(
        &policy,
        fixture_outcome == FixtureOutcome::Passed,
    )]);
    completed.workspace_root = Some(PathBuf::from("/tmp/acacia-envelope-tests"));
    completed.installed_adapters = vec![InstalledAdapterReport::observed_for_test(
        ScenarioAdapter::RuntimePlay,
        PathBuf::from("/tmp/acacia-envelope-tests"),
        InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
        InstalledClockControl::None,
        InstalledRandomnessControl::None,
    )];
    completed.capability_decision =
        crate::CapabilityExecutionDecision::for_test(authority.execution_id().clone(), Vec::new());
    completed.artifacts = ScenarioArtifactSet::default();
    let outcome = ScenarioOutcomeEvidence::completed(
        &authority,
        CompletedScenarioEvidence::for_test(completed),
    )
    .unwrap();
    let record =
        AutomatedScenarioEvidenceRecord::from_runtime(&authority, Some(fixture()), outcome)
            .unwrap();
    AutomatedEvidenceReport::new(
        target,
        EvidenceDigest::from_bytes(b"acceptance test catalog"),
        BTreeSet::from([authority.execution_id().clone()]),
        vec![record],
        Vec::new(),
    )
    .unwrap()
}

fn envelope(invocation: &str) -> (AutomatedEvidenceEnvelope, RunIdentity) {
    envelope_for(
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
        FixtureOutcome::Passed,
        invocation,
    )
}

fn envelope_for(
    target: ExecutionTarget,
    fixture_outcome: FixtureOutcome,
    invocation: &str,
) -> (AutomatedEvidenceEnvelope, RunIdentity) {
    let report = report(target, fixture_outcome);
    let subject = subject(target);
    let payload = AutomatedEvidenceEnvelope::canonical_payload_digest(&report, &subject).unwrap();
    let provenance = RunProvenance::new(RunProvenanceInput {
        repository: RepositoryState::new(
            GitCommit::parse(subject.repository_revision()).unwrap(),
            false,
        ),
        catalog_digest: EvidenceDigest::from_bytes(b"acceptance test catalog"),
        host_triple: "test-host".to_owned(),
        tool_versions: vec![ToolVersion::new("acacia-acceptance", "test").unwrap()],
        features: Vec::new(),
        seed: None,
        fixture_digests: vec![
            NamedDigest::new(
                "fixture-inventory",
                subject.fixture_inventory_digest().clone(),
            )
            .unwrap(),
        ],
        log_digests: vec![NamedDigest::new("acceptance-report", payload.clone()).unwrap()],
    })
    .unwrap();
    let run = RunIdentity::new(
        invocation,
        payload,
        "acceptance runner",
        target.environment().as_str(),
        provenance,
    )
    .unwrap();
    (
        AutomatedEvidenceEnvelope::new(report, run.clone(), subject).unwrap(),
        run,
    )
}

#[test]
fn canonical_dev_fixtures_are_exact_deterministic_codec_output() {
    let update = std::env::var_os("ACACIA_UPDATE_EVIDENCE_FIXTURES").is_some();
    for (target, fixture_outcome, fixture_name) in [
        (
            ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
            FixtureOutcome::Passed,
            "automated-headless-passed.ndjson",
        ),
        (
            ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
            FixtureOutcome::Failed,
            "automated-headless-failed.ndjson",
        ),
        (
            ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Gpu),
            FixtureOutcome::Passed,
            "automated-gpu-passed.ndjson",
        ),
    ] {
        let (first, _) = envelope_for(target, fixture_outcome, "acacia-dev canonical fixture");
        let (second, _) = envelope_for(target, fixture_outcome, "acacia-dev canonical fixture");
        assert_eq!(first, second);
        let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/evidence")
            .join(fixture_name);
        if update {
            fs::write(&fixture_path, first.as_bytes()).unwrap();
        }
        let fixture_bytes = fs::read(&fixture_path).unwrap();
        assert_eq!(first.as_bytes(), fixture_bytes);

        let parsed = AutomatedEvidenceEnvelope::parse(&fixture_bytes).unwrap();
        assert_eq!(parsed, first);
        assert_eq!(parsed.encode(), fixture_bytes);
        assert_eq!(parsed.target(), target);
        assert_eq!(
            parsed.is_success(),
            fixture_outcome == FixtureOutcome::Passed
        );
        assert!(
            parsed
                .marker()
                .ends_with(&format!("binding={}", parsed.binding_digest()))
        );
    }
}

#[test]
fn automated_envelope_round_trips_exact_canonical_bytes() {
    let (envelope, run) = envelope("run-one");
    let encoded = envelope.encode();
    let parsed = AutomatedEvidenceEnvelope::parse(&encoded).unwrap();

    assert_eq!(parsed, envelope);
    assert_eq!(parsed.as_bytes(), encoded);
    assert!(parsed.run().matches_identity(&run));
    assert!(parsed.is_success());
    assert!(parsed.marker().contains("unavailable=0"));
    assert!(
        parsed
            .marker()
            .ends_with(&format!("binding={}", parsed.binding_digest()))
    );
}

#[test]
fn final_marker_binds_the_exact_canonical_document() {
    let (first, _) = envelope("run-one");
    let (second, _) = envelope("run-two");

    assert_ne!(first.binding_digest(), second.binding_digest());
    assert_ne!(first.marker(), second.marker());
    assert!(
        first
            .marker()
            .ends_with(&format!("binding={}", first.binding_digest()))
    );
    assert!(
        second
            .marker()
            .ends_with(&format!("binding={}", second.binding_digest()))
    );
}

#[test]
fn qualification_view_borrows_the_exact_document_and_semantic_evidence() {
    let (envelope, _) = envelope("run-one");
    let view = envelope.qualification_view();

    assert_eq!(view.canonical_bytes, envelope.as_bytes());
    assert_eq!(view.evidence.subject.target, envelope.target());
    assert_eq!(view.evidence.scenarios.len(), 1);
    assert_eq!(
        view.evidence.scenarios[0].fixture.as_ref().unwrap().files[0]
            .content
            .bytes,
        b"[project]\nname = \"envelope-tests\"\n"
    );
    assert_eq!(
        view.evidence.scenarios[0]
            .execution
            .validated_observations
            .len(),
        1
    );
}

#[test]
fn automated_envelope_rejects_same_payload_transplanted_to_another_run() {
    let (first, _) = envelope("run-one");
    let (second, _) = envelope("run-two");
    let first = String::from_utf8(first.encode()).unwrap();
    let second = String::from_utf8(second.encode()).unwrap();
    let first_run = first
        .lines()
        .find(|line| line.contains("\"record\":\"run\""))
        .unwrap();
    let second_run = second
        .lines()
        .find(|line| line.contains("\"record\":\"run\""))
        .unwrap();
    let replay = first.replacen(first_run, second_run, 1);

    let error = AutomatedEvidenceEnvelope::parse(replay.as_bytes())
        .expect_err("one payload cannot be replayed under another run");
    assert!(error.contains("outer binding"));
}

#[test]
fn automated_envelope_rejects_subject_scenario_and_numeric_tampering() {
    let (envelope, _) = envelope("run-one");
    let encoded = String::from_utf8(envelope.encode()).unwrap();

    let changed_revision = encoded.replacen(
        "1111111111111111111111111111111111111111",
        "2222222222222222222222222222222222222222",
        1,
    );
    assert!(
        AutomatedEvidenceEnvelope::parse(changed_revision.as_bytes())
            .unwrap_err()
            .contains("subject digest")
    );

    let changed_scenario = encoded.replacen(
        "Canonical automated envelope",
        "Forged automated envelope",
        1,
    );
    assert!(
        AutomatedEvidenceEnvelope::parse(changed_scenario.as_bytes())
            .unwrap_err()
            .contains("scenario")
    );

    let leading_source_line = encoded.replacen("\"source_line\":4", "\"source_line\":04", 1);
    assert!(AutomatedEvidenceEnvelope::parse(leading_source_line.as_bytes()).is_err());
}

#[test]
fn automated_envelope_rejects_unknown_fields_and_noncanonical_line_endings() {
    let (envelope, _) = envelope("run-one");
    let encoded = String::from_utf8(envelope.encode()).unwrap();
    let unknown = encoded.replacen(
        "\"record\":\"schema\"",
        "\"record\":\"schema\",\"extra\":true",
        1,
    );

    assert!(AutomatedEvidenceEnvelope::parse(unknown.as_bytes()).is_err());
    assert!(AutomatedEvidenceEnvelope::parse(encoded.replace('\n', "\r\n").as_bytes()).is_err());
}

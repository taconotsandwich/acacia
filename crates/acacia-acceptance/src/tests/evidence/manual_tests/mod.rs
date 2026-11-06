use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_validation::{
    EvidenceDigest, GitCommit, NamedDigest, RepositoryState, RunProvenance, RunProvenanceInput,
    ToolVersion,
};

use super::{
    ManualEvidenceSubmission, ManualJudgment, ManualReviewerIdentityBasis, ManualScenarioJudgment,
    test_run_provenance,
};
use crate::{
    AcceptanceEnvironment, AutomationMode, ExecutionTarget, FeatureCorpusSnapshot,
    FixtureFileIdentity, FixtureIdentity, FixtureSourceKind, ReviewedFeatureCorpus,
    ScenarioCatalog, ScenarioReviewStatus, contract::TestAuthorityScenario,
    fixture::fixture_content_digest,
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct ManualTestCorpus {
    root: PathBuf,
    reviewed: ReviewedFeatureCorpus,
    fixtures: BTreeMap<String, FixtureIdentity>,
}

impl Drop for ManualTestCorpus {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn corpus(scenarios: &[(TestAuthorityScenario, ScenarioReviewStatus)]) -> ManualTestCorpus {
    let root = std::env::temp_dir().join(format!(
        "acacia-manual-wire-test-{}-{}",
        std::process::id(),
        TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let feature_root = root.join("crates/acacia-acceptance/tests/features");
    fs::create_dir_all(&feature_root).unwrap();
    for (scenario, _) in scenarios {
        let destination = root.join(scenario.relative_path());
        fs::write(destination, scenario.source()).unwrap();
    }
    let root = fs::canonicalize(root).unwrap();
    let snapshot = FeatureCorpusSnapshot::capture(&feature_root).unwrap();
    let catalog = ScenarioCatalog::from_test_authority(scenarios).unwrap();
    let reviewed = catalog.review_for_tests(&root, snapshot).unwrap();
    let fixtures = reviewed
        .metadata()
        .iter()
        .map(|metadata| {
            (
                metadata.scenario_id.to_string(),
                fixture(&root, metadata.scenario_id.as_str()),
            )
        })
        .collect();
    ManualTestCorpus {
        root,
        reviewed,
        fixtures,
    }
}

fn fixture(root: &Path, scenario_id: &str) -> FixtureIdentity {
    let contents = format!("[project]\nname = \"{scenario_id}\"\n").into_bytes();
    let files = vec![FixtureFileIdentity {
        relative_path: "acacia.toml".to_owned(),
        permission_mode: 0o644,
        byte_length: contents.len() as u64,
        content_digest: EvidenceDigest::from_bytes(&contents),
        contents,
    }];
    FixtureIdentity {
        name: format!("fixture-{scenario_id}"),
        source_kind: FixtureSourceKind::Local,
        source_path: root.join("fixtures").join(scenario_id),
        content_digest: fixture_content_digest(&files),
        files,
    }
}

fn target(environment: AcceptanceEnvironment) -> ExecutionTarget {
    ExecutionTarget::new(AutomationMode::Manual, environment)
}

fn judgments_for(
    corpus: &ManualTestCorpus,
    target: ExecutionTarget,
    judgment: ManualJudgment,
) -> Vec<ManualScenarioJudgment> {
    corpus
        .reviewed
        .metadata()
        .iter()
        .filter(|metadata| target.matches(metadata))
        .flat_map(|metadata| metadata.execution_ids())
        .map(|execution_id| ManualScenarioJudgment::new(execution_id, judgment))
        .collect()
}

fn provenance() -> RunProvenance {
    test_run_provenance(EvidenceDigest::from_bytes(b"manual qualification catalog"))
}

fn exact_provenance(
    corpus: &ManualTestCorpus,
    target: ExecutionTarget,
    payload_digest: EvidenceDigest,
) -> RunProvenance {
    let catalog_digest = crate::qualification::acceptance_catalog_digest(
        &corpus.reviewed,
        "1111111111111111111111111111111111111111",
        target,
    )
    .unwrap();
    let fixture_digest = crate::fixture_inventory_digest(&corpus.fixtures).unwrap();
    RunProvenance::new(RunProvenanceInput {
        repository: RepositoryState::new(
            GitCommit::parse("1111111111111111111111111111111111111111").unwrap(),
            false,
        ),
        catalog_digest,
        host_triple: "test-host".to_owned(),
        tool_versions: vec![ToolVersion::new("acacia-acceptance", "test").unwrap()],
        features: Vec::new(),
        seed: None,
        fixture_digests: vec![NamedDigest::new("fixture-inventory", fixture_digest).unwrap()],
        log_digests: vec![NamedDigest::new("acceptance-report", payload_digest).unwrap()],
    })
    .unwrap()
}

fn submission(
    corpus: &ManualTestCorpus,
    environment: AcceptanceEnvironment,
    judgment: ManualJudgment,
    reviewer: &str,
    invocation: &str,
) -> ManualEvidenceSubmission {
    let target = target(environment);
    let content = format!(
        "{reviewer} applied the reviewed independent procedure for {}",
        target.environment()
    )
    .into_bytes();
    let judgments = judgments_for(corpus, target, judgment);
    let artifact_digest = EvidenceDigest::from_bytes(&content);
    let payload_digest = ManualEvidenceSubmission::canonical_payload_digest(
        &corpus.reviewed,
        &corpus.fixtures,
        target,
        &judgments,
        "1111111111111111111111111111111111111111",
        reviewer,
        "inspect the isolated fixture and record an independent human judgment",
        "manual-review.txt",
        "text/plain",
        &content,
        &artifact_digest,
    )
    .unwrap();
    ManualEvidenceSubmission::new(
        &corpus.reviewed,
        &corpus.fixtures,
        target,
        judgments,
        "1111111111111111111111111111111111111111",
        reviewer,
        "inspect the isolated fixture and record an independent human judgment",
        "manual-review.txt",
        "text/plain",
        content.clone(),
        artifact_digest,
        invocation,
        "independent reviewer",
        target.environment().as_str(),
        exact_provenance(corpus, target, payload_digest),
    )
    .unwrap()
}

fn valid_submission() -> (ManualTestCorpus, ManualEvidenceSubmission) {
    let corpus = corpus(&[(
        TestAuthorityScenario::ManualHeadless,
        ScenarioReviewStatus::Approved,
    )]);
    let submission = submission(
        &corpus,
        AcceptanceEnvironment::Headless,
        ManualJudgment::Conforms,
        "reviewer:alice",
        "manual-run-one",
    );
    (corpus, submission)
}

#[test]
fn canonical_manual_submission_round_trips_exact_bytes() {
    let (_corpus, submission) = valid_submission();
    let encoded = submission.encode();
    assert_eq!(
        ManualEvidenceSubmission::parse(&encoded).unwrap(),
        submission
    );
    assert_eq!(submission.as_bytes(), encoded);
    assert!(encoded.ends_with(b"\n"));
    assert!(!encoded.ends_with(b"\n\n"));
    assert!(
        std::str::from_utf8(&encoded)
            .unwrap()
            .lines()
            .all(|line| { serde_json::from_str::<serde_json::Value>(line).is_ok() })
    );
}

#[test]
fn manual_judgment_counts_distinguish_conformance_from_nonconformance() {
    let conforming_corpus = corpus(&[(
        TestAuthorityScenario::ManualHeadless,
        ScenarioReviewStatus::Approved,
    )]);
    let conforming = submission(
        &conforming_corpus,
        AcceptanceEnvironment::Headless,
        ManualJudgment::Conforms,
        "reviewer:alice",
        "manual-conforms",
    );
    assert_eq!(conforming.summary().selected(), 1);
    assert_eq!(conforming.summary().conforms(), 1);
    assert_eq!(conforming.summary().does_not_conform(), 0);
    assert!(conforming.is_success());

    let rejecting_corpus = corpus(&[(
        TestAuthorityScenario::ManualEditor,
        ScenarioReviewStatus::Approved,
    )]);
    let rejecting = submission(
        &rejecting_corpus,
        AcceptanceEnvironment::Editor,
        ManualJudgment::DoesNotConform,
        "reviewer:bob",
        "manual-does-not-conform",
    );
    assert_eq!(rejecting.summary().selected(), 1);
    assert_eq!(rejecting.summary().conforms(), 0);
    assert_eq!(rejecting.summary().does_not_conform(), 1);
    assert!(!rejecting.is_success());
}

#[test]
fn outline_judgments_bind_exact_case_identity_row_order_and_counts() {
    let (_corpus, ordinary) = valid_submission();
    let encoded = ordinary.synthesize_outline_cases_for_wire_test().unwrap();
    let outline = ManualEvidenceSubmission::parse(&encoded).unwrap();
    let [first, second] = outline.judgments() else {
        panic!("synthetic outline evidence must contain two exact rows");
    };
    assert_eq!(
        first.execution_id().case_id().unwrap().as_str(),
        "first-case"
    );
    assert_eq!(
        second.execution_id().case_id().unwrap().as_str(),
        "second-case"
    );
    assert_eq!(first.judgment(), ManualJudgment::Conforms);
    assert_eq!(second.judgment(), ManualJudgment::DoesNotConform);
    assert_eq!(outline.summary().selected(), 2);
    assert_eq!(outline.summary().conforms(), 1);
    assert_eq!(outline.summary().does_not_conform(), 1);

    let mut lines = encoded
        .split_inclusive(|byte| *byte == b'\n')
        .map(<[u8]>::to_vec)
        .collect::<Vec<_>>();
    lines.swap(4, 5);
    assert!(ManualEvidenceSubmission::parse(&lines.concat()).is_err());

    let mut duplicated = encoded
        .split_inclusive(|byte| *byte == b'\n')
        .map(<[u8]>::to_vec)
        .collect::<Vec<_>>();
    duplicated[5] = duplicated[4].clone();
    assert!(ManualEvidenceSubmission::parse(&duplicated.concat()).is_err());
}

#[test]
fn reviewer_identity_is_asserted_provenance_not_authentication() {
    let (_corpus, submission) = valid_submission();
    assert_eq!(
        submission.reviewer_identity_basis(),
        ManualReviewerIdentityBasis::AssertedProvenance
    );
    assert!(
        !submission
            .reviewer_identity_basis()
            .is_cryptographically_authenticated()
    );
    assert_eq!(submission.reviewer_identity(), "reviewer:alice");
}

#[test]
fn manual_submission_binds_review_artifact_revision_and_run() {
    let (_corpus, submission) = valid_submission();
    let encoded = std::str::from_utf8(submission.as_bytes()).unwrap();
    for changed in [
        encoded.replacen("reviewer:alice", "reviewer:bobby", 1),
        encoded.replacen(
            "1111111111111111111111111111111111111111",
            "2222222222222222222222222222222222222222",
            1,
        ),
        encoded.replacen("manual-review.txt", "other-review.txt", 1),
        encoded.replacen("manual-run-one", "manual-run-two", 1),
    ] {
        assert!(ManualEvidenceSubmission::parse(changed.as_bytes()).is_err());
    }
    assert_eq!(
        submission.judgment_artifact().content_digest(),
        &EvidenceDigest::from_bytes(submission.judgment_artifact().content())
    );
    assert_eq!(
        submission.run().subject_digest(),
        submission.payload_digest()
    );
}

#[test]
fn manual_constructor_rejects_stale_payload_provenance() {
    let corpus = corpus(&[(
        TestAuthorityScenario::ManualHeadless,
        ScenarioReviewStatus::Approved,
    )]);
    let target = target(AcceptanceEnvironment::Headless);
    let judgments = judgments_for(&corpus, target, ManualJudgment::Conforms);
    let content = b"independent review";
    let artifact_digest = EvidenceDigest::from_bytes(content);
    let error = ManualEvidenceSubmission::new(
        &corpus.reviewed,
        &corpus.fixtures,
        target,
        judgments,
        "1111111111111111111111111111111111111111",
        "reviewer:alice",
        "inspect the fixture independently",
        "manual-review.txt",
        "text/plain",
        content,
        artifact_digest,
        "manual-stale-payload",
        "independent reviewer",
        "headless",
        exact_provenance(
            &corpus,
            target,
            EvidenceDigest::from_bytes(b"stale manual payload"),
        ),
    )
    .unwrap_err();

    assert!(error.contains("canonical payload"), "{error}");
}

#[test]
fn strict_manual_codec_rejects_unknown_fields_and_noncanonical_bytes() {
    let (_corpus, submission) = valid_submission();
    let encoded = submission.encode();
    let source = std::str::from_utf8(&encoded).unwrap();
    let unknown = source.replacen(
        "{\"record\":\"schema\",",
        "{\"record\":\"schema\",\"unknown\":true,",
        1,
    );
    assert!(ManualEvidenceSubmission::parse(unknown.as_bytes()).is_err());
    assert!(ManualEvidenceSubmission::parse(encoded.strip_suffix(b"\n").unwrap()).is_err());

    let mut doubled = encoded.clone();
    doubled.push(b'\n');
    assert!(ManualEvidenceSubmission::parse(&doubled).is_err());

    let crlf = source.replace('\n', "\r\n");
    assert!(ManualEvidenceSubmission::parse(crlf.as_bytes()).is_err());
}

#[test]
fn legacy_tsv_manual_evidence_is_rejected_without_fallback() {
    let legacy = b"acacia-acceptance-manual-evidence\tschema=legacy\nreviewer\talice\n";
    let error = ManualEvidenceSubmission::parse(legacy).unwrap_err();
    assert!(
        error.contains("canonical NDJSON") || error.contains("parse canonical NDJSON"),
        "{error}"
    );
}

#[test]
fn artifact_transplants_and_run_replays_are_rejected() {
    let first_corpus = corpus(&[(
        TestAuthorityScenario::ManualHeadless,
        ScenarioReviewStatus::Approved,
    )]);
    let first = submission(
        &first_corpus,
        AcceptanceEnvironment::Headless,
        ManualJudgment::Conforms,
        "reviewer:alice",
        "manual-run-one",
    )
    .encode();
    let second_corpus = corpus(&[(
        TestAuthorityScenario::ManualEditor,
        ScenarioReviewStatus::Approved,
    )]);
    let second = submission(
        &second_corpus,
        AcceptanceEnvironment::Editor,
        ManualJudgment::DoesNotConform,
        "reviewer:bob",
        "manual-run-two",
    )
    .encode();
    let mut first_lines = first
        .split_inclusive(|byte| *byte == b'\n')
        .map(<[u8]>::to_vec)
        .collect::<Vec<_>>();
    let second_lines = second
        .split_inclusive(|byte| *byte == b'\n')
        .map(<[u8]>::to_vec)
        .collect::<Vec<_>>();

    first_lines[3] = second_lines[3].clone();
    let artifact_transplant = first_lines.concat();
    assert!(ManualEvidenceSubmission::parse(&artifact_transplant).is_err());

    let mut replay_lines = first
        .split_inclusive(|byte| *byte == b'\n')
        .map(<[u8]>::to_vec)
        .collect::<Vec<_>>();
    let replay_run_index = replay_lines.len() - 2;
    let second_run_index = second_lines.len() - 2;
    replay_lines[replay_run_index] = second_lines[second_run_index].clone();
    let replay = replay_lines.concat();
    assert!(ManualEvidenceSubmission::parse(&replay).is_err());
}

#[test]
fn manual_constructor_requires_exact_reviewed_execution_and_fixture_inventories() {
    let corpus = corpus(&[(
        TestAuthorityScenario::ManualHeadless,
        ScenarioReviewStatus::Approved,
    )]);
    let content = b"review";
    let error = ManualEvidenceSubmission::new(
        &corpus.reviewed,
        &corpus.fixtures,
        target(AcceptanceEnvironment::Headless),
        Vec::new(),
        "1111111111111111111111111111111111111111",
        "reviewer",
        "procedure",
        "review.txt",
        "text/plain",
        content,
        EvidenceDigest::from_bytes(content),
        "manual-run",
        "reviewer",
        "headless",
        provenance(),
    )
    .unwrap_err();
    assert!(error.contains("exact reviewed target inventory"));

    let mut extra_fixtures = corpus.fixtures.clone();
    extra_fixtures.insert(
        "not-reviewed-001".to_owned(),
        fixture(&corpus.root, "not-reviewed-001"),
    );
    let target = target(AcceptanceEnvironment::Headless);
    let error = ManualEvidenceSubmission::new(
        &corpus.reviewed,
        &extra_fixtures,
        target,
        judgments_for(&corpus, target, ManualJudgment::Conforms),
        "1111111111111111111111111111111111111111",
        "reviewer",
        "procedure",
        "review.txt",
        "text/plain",
        content,
        EvidenceDigest::from_bytes(content),
        "manual-run",
        "reviewer",
        "headless",
        provenance(),
    )
    .unwrap_err();
    assert!(error.contains("closed feature corpus"));
}

#[test]
fn disputed_manual_contracts_cannot_be_resolved_by_a_human_judgment() {
    let corpus = corpus(&[(
        TestAuthorityScenario::ManualHeadless,
        ScenarioReviewStatus::Disputed,
    )]);
    let target = target(AcceptanceEnvironment::Headless);
    let content = b"review";
    let error = ManualEvidenceSubmission::new(
        &corpus.reviewed,
        &corpus.fixtures,
        target,
        judgments_for(&corpus, target, ManualJudgment::Conforms),
        "1111111111111111111111111111111111111111",
        "reviewer",
        "procedure",
        "review.txt",
        "text/plain",
        content,
        EvidenceDigest::from_bytes(content),
        "manual-run",
        "reviewer",
        "headless",
        provenance(),
    )
    .unwrap_err();
    assert!(error.contains("disputed contracts"));
}

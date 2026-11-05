use std::collections::VecDeque;

use acacia_validation::{EvidenceDigest, GitCommit, RepositoryState};

use super::*;
use crate::{
    AcceptanceEnvironment, AutomationMode,
    contract::TestAuthorityScenario,
    fixture_inventory_digest,
    qualification::test_support::{
        TEST_REVISION, TempRepository, automated, automated_report,
        automated_report_with_catalog_digest, fixtures, reviewed_corpus, scenario,
    },
};

fn commit(digit: char) -> GitCommit {
    GitCommit::parse(digit.to_string().repeat(40)).unwrap()
}

fn seed_for(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    target: ExecutionTarget,
) -> AcceptanceRunAuthoritySeed {
    let repository = RepositoryState::new(GitCommit::parse(TEST_REVISION).unwrap(), true);
    let formal_catalog_digest = acceptance_catalog_digest(reviewed, TEST_REVISION, target).unwrap();
    AcceptanceRunAuthoritySeed {
        subject: AutomatedRunSubject::new(
            target,
            EvidenceDigest::from_bytes(b"acceptance-executable"),
            reviewed.digest().clone(),
            fixture_inventory_digest(fixtures).unwrap(),
            TEST_REVISION,
        ),
        repository,
        formal_catalog_digest,
        closed_catalog_digest: reviewed.catalog_digest().clone(),
        executor: "acceptance-test-executor".to_owned(),
    }
}

#[test]
fn stable_observation_retains_the_exact_head_and_dirty_state() {
    let mut heads = VecDeque::from([commit('1'), commit('1')]);
    let mut statuses = VecDeque::from([b" M tracked\n".to_vec(), b" M tracked\n".to_vec()]);
    let (repository, captured) = capture_stable_observation(
        || Ok(heads.pop_front().unwrap()),
        || Ok(statuses.pop_front().unwrap()),
        |head| Ok(head.as_str().to_owned()),
    )
    .unwrap();

    assert_eq!(repository.commit().as_str(), captured);
    assert!(repository.is_dirty());
}

#[test]
fn stable_observation_rejects_a_head_change() {
    let mut heads = VecDeque::from([commit('1'), commit('2')]);
    let mut statuses = VecDeque::from([Vec::new(), Vec::new()]);
    let error = capture_stable_observation(
        || Ok(heads.pop_front().unwrap()),
        || Ok(statuses.pop_front().unwrap()),
        |_| Ok(()),
    )
    .unwrap_err();

    assert!(error.contains("Git HEAD changed"));
}

#[test]
fn stable_observation_rejects_a_status_change() {
    let mut heads = VecDeque::from([commit('1'), commit('1')]);
    let mut statuses = VecDeque::from([Vec::new(), b"?? new-file\n".to_vec()]);
    let error = capture_stable_observation(
        || Ok(heads.pop_front().unwrap()),
        || Ok(statuses.pop_front().unwrap()),
        |_| Ok(()),
    )
    .unwrap_err();

    assert!(error.contains("worktree status changed"));
}

#[test]
fn git_head_parser_requires_one_canonical_newline_terminated_object_id() {
    assert_eq!(
        parse_git_head(format!("{}\n", "a".repeat(40)).as_bytes())
            .unwrap()
            .as_str(),
        "a".repeat(40)
    );
    assert!(parse_git_head("a".repeat(40).as_bytes()).is_err());
    assert!(parse_git_head(format!("{}\n", "A".repeat(40)).as_bytes()).is_err());
    assert!(parse_git_head(format!("{}\n\n", "a".repeat(40)).as_bytes()).is_err());
}

#[test]
fn target_validation_rejects_manual_and_unauthored_targets() {
    let repository = TempRepository::new();
    scenario(&repository, TestAuthorityScenario::HeadlessA);
    let reviewed = reviewed_corpus(&repository);

    let manual = ExecutionTarget::new(AutomationMode::Manual, AcceptanceEnvironment::Headless);
    assert!(
        require_automated_authored_target(&reviewed, manual)
            .unwrap_err()
            .contains("requires an automated target")
    );
    assert!(
        require_automated_authored_target(&reviewed, automated(AcceptanceEnvironment::Gpu))
            .unwrap_err()
            .contains("absent from the reviewed feature corpus")
    );
}

#[test]
fn binding_records_exact_target_catalog_fixture_and_payload_provenance() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let reviewed = reviewed_corpus(&repository);
    let fixtures = fixtures(&metadata);
    let target = automated(AcceptanceEnvironment::Headless);
    let report = automated_report(&reviewed, &fixtures, target);
    let seed = seed_for(&reviewed, &fixtures, target);

    let authority = seed.bind(&report).unwrap();
    let payload =
        AutomatedEvidenceEnvelope::canonical_payload_digest(&report, authority.subject()).unwrap();
    let provenance = authority.run().provenance();

    assert_eq!(authority.subject().target(), target);
    assert_eq!(authority.run().subject_digest(), &payload);
    assert_eq!(provenance.catalog_digest(), &seed.formal_catalog_digest);
    assert_eq!(provenance.fixture_digests().len(), 1);
    assert_eq!(provenance.fixture_digests()[0].name(), "fixture-inventory");
    assert_eq!(
        provenance.fixture_digests()[0].digest(),
        authority.subject().fixture_inventory_digest()
    );
    assert_eq!(provenance.log_digests().len(), 1);
    assert_eq!(provenance.log_digests()[0].name(), "acceptance-report");
    assert_eq!(provenance.log_digests()[0].digest(), &payload);
}

#[test]
fn binding_rejects_target_or_closed_catalog_drift() {
    let repository = TempRepository::new();
    let metadata = vec![
        scenario(&repository, TestAuthorityScenario::HeadlessA),
        scenario(&repository, TestAuthorityScenario::Gpu),
    ];
    let reviewed = reviewed_corpus(&repository);
    let fixtures = fixtures(&metadata);
    let headless = automated(AcceptanceEnvironment::Headless);
    let seed = seed_for(&reviewed, &fixtures, headless);
    let gpu = automated_report(&reviewed, &fixtures, automated(AcceptanceEnvironment::Gpu));
    assert!(seed.bind(&gpu).unwrap_err().contains("differs"));

    let stale = automated_report_with_catalog_digest(
        &reviewed,
        &fixtures,
        headless,
        EvidenceDigest::from_bytes(b"stale-closed-catalog"),
    );
    assert!(
        seed.bind(&stale)
            .unwrap_err()
            .contains("captured closed catalog")
    );
}

#[test]
fn rebinding_after_a_run_failure_changes_the_payload_and_run_identity() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let reviewed = reviewed_corpus(&repository);
    let fixtures = fixtures(&metadata);
    let target = automated(AcceptanceEnvironment::Headless);
    let mut report = automated_report(&reviewed, &fixtures, target);
    let seed = seed_for(&reviewed, &fixtures, target);

    let first = seed.bind(&report).unwrap();
    report
        .record_run_failure(
            "run.qualification-invalid",
            "first qualification rejected the document",
        )
        .unwrap();
    let second = seed.bind(&report).unwrap();

    assert_ne!(first.run().subject_digest(), second.run().subject_digest());
    assert_ne!(first.run(), second.run());
    assert_eq!(first.subject(), second.subject());
}

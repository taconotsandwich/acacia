use crate::{
    EvidenceArtifact, EvidenceBundle, EvidenceBundleParseError, EvidenceBundleSet,
    EvidenceBundleSetParseError, EvidenceDefinitionId, EvidenceDigest, EvidenceIssue,
    EvidenceMapping, EvidenceMergeError, EvidenceMergeMode, EvidenceSubject, GitCommit,
    NamedDigest, OracleId, RepositoryState, RequirementId, RunIdentity, RunProvenance,
    RunProvenanceInput, RunProvenanceParseError, TargetCardinality, ToolVersion, ValidationOutcome,
};

const COMMIT_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const COMMIT_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[test]
fn repository_commit_is_a_canonical_typed_object_id() {
    assert_eq!(GitCommit::parse(COMMIT_A).unwrap().as_str(), COMMIT_A);
    for invalid in [
        "",
        "revision-a",
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "gggggggggggggggggggggggggggggggggggggggg",
    ] {
        assert!(GitCommit::parse(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn provenance_round_trips_only_in_canonical_order() {
    let provenance = provenance(COMMIT_A, false, b"catalog-a");
    let encoded = provenance.encode_json();
    let parsed = RunProvenance::parse_json(&encoded).unwrap();

    assert_eq!(parsed, provenance);
    assert_eq!(
        parsed
            .tool_versions()
            .iter()
            .map(ToolVersion::name)
            .collect::<Vec<_>>(),
        ["cargo", "rustc"]
    );
    assert_eq!(parsed.features(), ["feature-a", "feature-b"]);
    assert_eq!(parsed.seed(), Some(41));
    assert!(encoded.contains("\"fixture_digests\""));
    assert!(encoded.contains("\"log_digests\""));

    let noncanonical = encoded.replacen('{', "{ ", 1);
    assert!(matches!(
        RunProvenance::parse_json(&noncanonical),
        Err(RunProvenanceParseError::Noncanonical)
    ));

    let mut unknown_nested = serde_json::to_value(&provenance).unwrap();
    unknown_nested["tool_versions"][0]
        .as_object_mut()
        .unwrap()
        .insert("ignored".to_owned(), serde_json::Value::Bool(true));
    assert!(matches!(
        RunProvenance::parse_json(&serde_json::to_string(&unknown_nested).unwrap()),
        Err(RunProvenanceParseError::Json(_))
    ));
}

#[test]
fn provenance_requires_tool_and_log_identity() {
    let error = RunProvenance::new(RunProvenanceInput {
        repository: RepositoryState::new(GitCommit::parse(COMMIT_A).unwrap(), false),
        catalog_digest: EvidenceDigest::from_bytes(b"catalog"),
        host_triple: "aarch64-apple-darwin".to_owned(),
        tool_versions: Vec::new(),
        features: Vec::new(),
        seed: None,
        fixture_digests: Vec::new(),
        log_digests: Vec::new(),
    })
    .unwrap_err();

    for expected in ["tool_versions", "log_digests"] {
        assert!(error.issues().iter().any(|issue| matches!(
            issue,
            EvidenceIssue::MissingRunField { field } if *field == expected
        )));
    }
}

#[test]
fn bundle_round_trip_revalidates_every_digest_and_rejects_noncanonical_json() {
    let bundle = bundle("run-a", COMMIT_A, false, b"catalog-a");
    let encoded = bundle.encode_json();
    let parsed = EvidenceBundle::parse_json(&encoded).unwrap();

    assert_eq!(parsed, bundle);
    assert!(encoded.contains("\"catalog_digest\""));
    assert!(encoded.contains("\"artifact\""));
    assert!(encoded.contains("\"log-a\""));

    let forged = encoded.replace("\"dirty\":false", "\"dirty\":true");
    assert!(matches!(
        EvidenceBundle::parse_json(&forged),
        Err(EvidenceBundleParseError::Validation(_))
    ));

    let noncanonical = encoded.replacen(',', ", ", 1);
    assert!(matches!(
        EvidenceBundle::parse_json(&noncanonical),
        Err(EvidenceBundleParseError::Noncanonical)
    ));

    let mut unknown_nested = serde_json::to_value(&bundle).unwrap();
    unknown_nested["mappings"][0]["observation"]["artifact"]
        .as_object_mut()
        .unwrap()
        .insert("ignored".to_owned(), serde_json::Value::Bool(true));
    assert!(matches!(
        EvidenceBundle::parse_json(&serde_json::to_string(&unknown_nested).unwrap()),
        Err(EvidenceBundleParseError::Json(_))
    ));
}

#[test]
fn merge_rejects_mixed_commits_catalogs_dirty_release_and_replayed_runs() {
    let first = bundle("run-a", COMMIT_A, false, b"catalog-a");
    let other_revision = bundle("run-b", COMMIT_B, false, b"catalog-a");
    assert!(matches!(
        EvidenceBundleSet::merge(
            EvidenceMergeMode::Development,
            vec![first.clone(), other_revision]
        ),
        Err(EvidenceMergeError::MixedCommit { index: 1, .. })
    ));

    let other_catalog = bundle("run-b", COMMIT_A, false, b"catalog-b");
    assert!(matches!(
        EvidenceBundleSet::merge(
            EvidenceMergeMode::Development,
            vec![first.clone(), other_catalog]
        ),
        Err(EvidenceMergeError::MixedCatalog { index: 1, .. })
    ));

    let dirty = bundle("run-b", COMMIT_A, true, b"catalog-a");
    assert!(matches!(
        EvidenceBundleSet::merge(
            EvidenceMergeMode::Release,
            vec![first.clone(), dirty.clone()]
        ),
        Err(EvidenceMergeError::DirtyRelease { index: 1 })
    ));
    EvidenceBundleSet::merge(EvidenceMergeMode::Development, vec![first.clone(), dirty]).unwrap();

    assert!(matches!(
        EvidenceBundleSet::merge(EvidenceMergeMode::Development, vec![first.clone(), first]),
        Err(EvidenceMergeError::DuplicateRun { .. })
    ));
}

#[test]
fn merged_bundle_set_has_stable_run_order_and_bound_identity() {
    let first = bundle("run-a", COMMIT_A, false, b"catalog-a");
    let second = bundle("run-b", COMMIT_A, false, b"catalog-a");
    let merged = EvidenceBundleSet::merge(
        EvidenceMergeMode::Release,
        vec![second.clone(), first.clone()],
    )
    .unwrap();

    assert_eq!(merged.mode(), EvidenceMergeMode::Release);
    assert_eq!(merged.repository_commit().as_str(), COMMIT_A);
    assert_eq!(
        merged.catalog_digest(),
        first.run().provenance().catalog_digest()
    );
    let mut expected_ids = vec![first.run().id(), second.run().id()];
    expected_ids.sort();
    assert_eq!(
        merged
            .bundles()
            .iter()
            .map(|bundle| bundle.run().id())
            .collect::<Vec<_>>(),
        expected_ids
    );
    assert_eq!(merged.encode_json(), merged.encode_json());
    assert_eq!(
        EvidenceBundleSet::parse_json(&merged.encode_json()).unwrap(),
        merged
    );

    let noncanonical = merged.encode_json().replacen(',', ", ", 1);
    assert!(matches!(
        EvidenceBundleSet::parse_json(&noncanonical),
        Err(EvidenceBundleSetParseError::Noncanonical)
    ));

    let wrong_summary = merged.encode_json().replacen(COMMIT_A, COMMIT_B, 1);
    assert!(matches!(
        EvidenceBundleSet::parse_json(&wrong_summary),
        Err(EvidenceBundleSetParseError::SummaryMismatch)
    ));
}

fn bundle(invocation: &str, commit: &str, dirty: bool, catalog: &[u8]) -> EvidenceBundle {
    let run = RunIdentity::new(
        invocation,
        EvidenceDigest::from_bytes(b"subject"),
        "test-executor",
        "test-host",
        provenance(commit, dirty, catalog),
    )
    .unwrap();
    let mapping = EvidenceMapping::new(
        &run,
        EvidenceSubject::new(
            EvidenceDefinitionId::parse("evidence.test-provenance").unwrap(),
            RequirementId::parse("test.evidence.provenance").unwrap(),
            OracleId::parse("independent-reference").unwrap(),
            "test-host",
        )
        .unwrap(),
        ValidationOutcome::Passed,
        EvidenceArtifact::new(
            "memory://artifact",
            "application/vnd.acacia.test",
            b"artifact bytes".to_vec(),
        )
        .unwrap(),
        TargetCardinality::new("test-case", 1, vec!["case-a".to_owned()]).unwrap(),
    )
    .unwrap();
    EvidenceBundle::new(run, vec![mapping]).unwrap()
}

fn provenance(commit: &str, dirty: bool, catalog: &[u8]) -> RunProvenance {
    RunProvenance::new(RunProvenanceInput {
        repository: RepositoryState::new(GitCommit::parse(commit).unwrap(), dirty),
        catalog_digest: EvidenceDigest::from_bytes(catalog),
        host_triple: "aarch64-apple-darwin".to_owned(),
        tool_versions: vec![
            ToolVersion::new("rustc", "1.90.0").unwrap(),
            ToolVersion::new("cargo", "1.90.0").unwrap(),
        ],
        features: vec!["feature-b".to_owned(), "feature-a".to_owned()],
        seed: Some(41),
        fixture_digests: vec![NamedDigest::new(
            "fixture-a",
            EvidenceDigest::from_bytes(b"fixture-a"),
        )
        .unwrap()],
        log_digests: vec![NamedDigest::new("log-a", EvidenceDigest::from_bytes(b"log-a")).unwrap()],
    })
    .unwrap()
}

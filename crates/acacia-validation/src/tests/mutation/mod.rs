use super::*;

fn digest(label: &str) -> EvidenceDigest {
    EvidenceDigest::from_bytes(label.as_bytes())
}

fn mutation_id(value: &str) -> MutationId {
    MutationId::parse(value).expect("valid mutation id")
}

fn control_id(value: &str) -> NegativeControlId {
    NegativeControlId::parse(value).expect("valid control id")
}

fn evidence(outcome: MutationOutcome) -> MutationEvidence {
    MutationEvidence::new(
        mutation_id("drop-return-value-001"),
        MutationSource::code_under_test(digest("exact source inputs")),
        digest("exact oracle inputs"),
        outcome,
    )
    .expect("valid mutation evidence")
}

#[test]
fn outcomes_are_distinct_and_only_caught_counts_as_detection() {
    let cases = [
        (MutationOutcome::Caught, "caught", true),
        (MutationOutcome::Survived, "survived", false),
        (MutationOutcome::Timeout, "timeout", false),
        (MutationOutcome::Unviable, "unviable", false),
    ];

    for (outcome, encoded, detected) in cases {
        let evidence = evidence(outcome);
        assert_eq!(outcome.as_str(), encoded);
        assert_eq!(outcome.counts_as_detection(), detected);
        assert_eq!(evidence.counts_as_detection(), detected);
        assert_eq!(evidence.outcome(), outcome);
        assert_eq!(MutationEvidence::parse(&evidence.encode()).unwrap(), evidence);
    }
}

#[test]
fn evidence_digest_binds_mutation_source_oracle_and_outcome_exactly() {
    let baseline = evidence(MutationOutcome::Caught);
    let changed_mutation = MutationEvidence::new(
        mutation_id("drop-return-value-002"),
        baseline.source().clone(),
        baseline.oracle_input_digest().clone(),
        baseline.outcome(),
    )
    .unwrap();
    let changed_source = MutationEvidence::new(
        baseline.mutation_id().clone(),
        MutationSource::code_under_test(digest("changed source inputs")),
        baseline.oracle_input_digest().clone(),
        baseline.outcome(),
    )
    .unwrap();
    let changed_oracle = MutationEvidence::new(
        baseline.mutation_id().clone(),
        baseline.source().clone(),
        digest("changed oracle inputs"),
        baseline.outcome(),
    )
    .unwrap();
    let changed_outcome = MutationEvidence::new(
        baseline.mutation_id().clone(),
        baseline.source().clone(),
        baseline.oracle_input_digest().clone(),
        MutationOutcome::Survived,
    )
    .unwrap();
    let transposed = MutationEvidence::new(
        baseline.mutation_id().clone(),
        MutationSource::code_under_test(baseline.oracle_input_digest().clone()),
        baseline.source_digest().clone(),
        baseline.outcome(),
    )
    .unwrap();

    for changed in [
        changed_mutation,
        changed_source,
        changed_oracle,
        changed_outcome,
        transposed,
    ] {
        assert_ne!(
            changed.digest(),
            baseline.digest(),
            "every bound field must influence the canonical evidence digest"
        );
    }
}

#[test]
fn evidence_expires_when_either_or_both_bound_inputs_change() {
    let evidence = evidence(MutationOutcome::Caught);
    let changed_source = MutationSource::code_under_test(digest("changed source inputs"));
    let changed_oracle = digest("changed oracle inputs");

    evidence
        .validate_current_inputs(evidence.source(), evidence.oracle_input_digest())
        .expect("the exact bound inputs remain current");
    assert_eq!(
        evidence
            .validate_current_inputs(&changed_source, evidence.oracle_input_digest())
            .unwrap_err(),
        MutationEvidenceError::Expired {
            changed: ExpiredMutationInput::Source,
        }
    );
    assert_eq!(
        evidence
            .validate_current_inputs(evidence.source(), &changed_oracle)
            .unwrap_err(),
        MutationEvidenceError::Expired {
            changed: ExpiredMutationInput::OracleInput,
        }
    );
    assert_eq!(
        evidence
            .validate_current_inputs(&changed_source, &changed_oracle)
            .unwrap_err(),
        MutationEvidenceError::Expired {
            changed: ExpiredMutationInput::SourceAndOracleInput,
        }
    );
}

#[test]
fn control_stimuli_have_distinct_recomputable_source_identities() {
    let sign = MutationSource::control_stimulus(
        control_id("gravity.wrong-sign"),
        b"gravity-scale=1;gravity-vector=0,9.81,0",
    );
    let magnitude = MutationSource::control_stimulus(
        control_id("gravity.wrong-magnitude"),
        b"gravity-scale=0.99;gravity-vector=0,-9.81,0",
    );
    assert_ne!(sign.digest(), magnitude.digest());

    let MutationSource::ControlStimulus(sign_stimulus) = &sign else {
        panic!("fixture constructs a control stimulus");
    };
    assert!(sign_stimulus.matches_canonical_bytes(b"gravity-scale=1;gravity-vector=0,9.81,0"));
    assert!(!sign_stimulus.matches_canonical_bytes(b"gravity-scale=1;gravity-vector=0,-9.81,0"));

    let evidence = MutationEvidence::new(
        mutation_id("gravity.inject-wrong-sign"),
        sign.clone(),
        digest("gravity oracle input"),
        MutationOutcome::Caught,
    )
    .unwrap();
    evidence
        .validate_current_inputs(&sign, evidence.oracle_input_digest())
        .unwrap();
    assert_eq!(
        evidence
            .validate_current_inputs(&magnitude, evidence.oracle_input_digest())
            .unwrap_err(),
        MutationEvidenceError::Expired {
            changed: ExpiredMutationInput::Source,
        }
    );
    assert_eq!(MutationEvidence::parse(&evidence.encode()).unwrap(), evidence);
}

#[test]
fn canonical_encoding_round_trips_and_rejects_aliases_or_reordering() {
    let evidence = evidence(MutationOutcome::Timeout);
    let encoded = evidence.encode();
    assert_eq!(MutationEvidence::parse(&encoded).unwrap(), evidence);

    let malformed = [
        encoded.trim_end_matches('\n').to_owned(),
        encoded.replace('\n', "\r\n"),
        encoded.replace("outcome\ttimeout", "outcome\tTIMEOUT"),
        encoded.replace("mutation\tdrop-return-value-001", "mutation\tDrop_Return_Value"),
        encoded.replace("source\t", "source-digest\t"),
        encoded.replacen("source\t", "oracle-input\t", 1),
        format!("{encoded}\n"),
    ];
    for candidate in malformed {
        assert!(
            MutationEvidence::parse(&candidate).is_err(),
            "noncanonical mutation evidence must be rejected: {candidate:?}"
        );
    }
}

#[test]
fn outcome_relabeling_cannot_turn_nondetection_into_detection() {
    for outcome in [
        MutationOutcome::Survived,
        MutationOutcome::Timeout,
        MutationOutcome::Unviable,
    ] {
        let evidence = evidence(outcome);
        let forged = evidence
            .encode()
            .replace(&format!("outcome\t{outcome}"), "outcome\tcaught");
        assert!(matches!(
            MutationEvidence::parse(&forged),
            Err(MutationEvidenceError::DigestMismatch { .. })
        ));

        let honestly_reclassified = MutationEvidence::new(
            evidence.mutation_id().clone(),
            evidence.source().clone(),
            evidence.oracle_input_digest().clone(),
            MutationOutcome::Caught,
        )
        .unwrap();
        assert_ne!(honestly_reclassified.digest(), evidence.digest());
        assert!(!evidence.counts_as_detection());
    }
}

#[test]
fn tampered_or_malformed_digests_fail_validation() {
    let mut tampered = evidence(MutationOutcome::Caught);
    tampered.digest = digest("unrelated valid digest");
    assert!(matches!(
        tampered.validate(),
        Err(MutationEvidenceError::DigestMismatch { .. })
    ));

    let mut malformed = evidence(MutationOutcome::Caught);
    malformed.source = MutationSource::code_under_test(EvidenceDigest("sha256:NOT-CANONICAL".to_owned()));
    assert_eq!(
        malformed.validate().unwrap_err(),
        MutationEvidenceError::InvalidDigest {
            field: "source",
            value: "sha256:NOT-CANONICAL".to_owned(),
        }
    );
}

#[test]
fn stale_evidence_cannot_be_refreshed_without_a_new_identity() {
    let old_source = digest("old source");
    let new_source = digest("new source");
    let oracle = digest("oracle");
    let stale = MutationEvidence::new(
        mutation_id("remove-bound-check-001"),
        MutationSource::code_under_test(old_source.clone()),
        oracle.clone(),
        MutationOutcome::Caught,
    )
    .unwrap();
    let refreshed = MutationEvidence::new(
        mutation_id("remove-bound-check-001"),
        MutationSource::code_under_test(new_source.clone()),
        oracle.clone(),
        MutationOutcome::Caught,
    )
    .unwrap();

    assert_ne!(stale.digest(), refreshed.digest());
    assert!(matches!(
        stale.validate_current_inputs(&MutationSource::code_under_test(new_source.clone()), &oracle),
        Err(MutationEvidenceError::Expired {
            changed: ExpiredMutationInput::Source,
        })
    ));
    assert!(matches!(
        refreshed.validate_current_inputs(&MutationSource::code_under_test(old_source), &oracle),
        Err(MutationEvidenceError::Expired {
            changed: ExpiredMutationInput::Source,
        })
    ));
}

#[test]
fn canonical_evidence_digest_matches_pinned_sha256_including_source_kind() {
    let caught = evidence(MutationOutcome::Caught);
    assert_eq!(
        caught.digest().as_str(),
        "sha256:65d994069ddc07d9c92e78ddf8024038b62fe9db80b505d8700f1c1f7311b8b2"
    );
}

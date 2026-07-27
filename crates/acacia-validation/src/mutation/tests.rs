use super::*;

fn digest(label: &str) -> EvidenceDigest {
    EvidenceDigest::from_bytes(label.as_bytes())
}

fn evidence(outcome: MutationOutcome) -> MutationEvidence {
    MutationEvidence::new(
        "drop-return-value-001",
        digest("exact source inputs"),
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
        assert_eq!(
            MutationEvidence::parse(&evidence.encode()).unwrap(),
            evidence
        );
    }
}

#[test]
fn evidence_digest_binds_mutation_source_oracle_and_outcome_exactly() {
    let baseline = evidence(MutationOutcome::Caught);
    let changed_mutation = MutationEvidence::new(
        "drop-return-value-002",
        baseline.source_digest().clone(),
        baseline.oracle_input_digest().clone(),
        baseline.outcome(),
    )
    .unwrap();
    let changed_source = MutationEvidence::new(
        baseline.mutation_id(),
        digest("changed source inputs"),
        baseline.oracle_input_digest().clone(),
        baseline.outcome(),
    )
    .unwrap();
    let changed_oracle = MutationEvidence::new(
        baseline.mutation_id(),
        baseline.source_digest().clone(),
        digest("changed oracle inputs"),
        baseline.outcome(),
    )
    .unwrap();
    let changed_outcome = MutationEvidence::new(
        baseline.mutation_id(),
        baseline.source_digest().clone(),
        baseline.oracle_input_digest().clone(),
        MutationOutcome::Survived,
    )
    .unwrap();
    let transposed = MutationEvidence::new(
        baseline.mutation_id(),
        baseline.oracle_input_digest().clone(),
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
    let changed_source = digest("changed source inputs");
    let changed_oracle = digest("changed oracle inputs");

    evidence
        .validate_current_inputs(evidence.source_digest(), evidence.oracle_input_digest())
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
            .validate_current_inputs(evidence.source_digest(), &changed_oracle)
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
fn canonical_encoding_round_trips_and_rejects_aliases_or_reordering() {
    let evidence = evidence(MutationOutcome::Timeout);
    let encoded = evidence.encode();
    assert_eq!(MutationEvidence::parse(&encoded).unwrap(), evidence);

    let malformed = [
        encoded.trim_end_matches('\n').to_owned(),
        encoded.replace('\n', "\r\n"),
        encoded.replace("outcome\ttimeout", "outcome\tTIMEOUT"),
        encoded.replace(
            "mutation\tdrop-return-value-001",
            "mutation\tDrop_Return_Value",
        ),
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
            evidence.mutation_id(),
            evidence.source_digest().clone(),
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
    malformed.source_digest = EvidenceDigest("sha256:NOT-CANONICAL".to_owned());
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
        "remove-bound-check-001",
        old_source.clone(),
        oracle.clone(),
        MutationOutcome::Caught,
    )
    .unwrap();
    let refreshed = MutationEvidence::new(
        "remove-bound-check-001",
        new_source.clone(),
        oracle.clone(),
        MutationOutcome::Caught,
    )
    .unwrap();

    assert_ne!(stale.digest(), refreshed.digest());
    assert!(matches!(
        stale.validate_current_inputs(&new_source, &oracle),
        Err(MutationEvidenceError::Expired {
            changed: ExpiredMutationInput::Source,
        })
    ));
    assert!(matches!(
        refreshed.validate_current_inputs(&old_source, &oracle),
        Err(MutationEvidenceError::Expired {
            changed: ExpiredMutationInput::Source,
        })
    ));
}

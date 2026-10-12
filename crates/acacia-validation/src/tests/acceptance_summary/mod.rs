use super::*;

fn summary() -> AcceptanceSummary {
    AcceptanceSummary {
        acceptance_digest: EvidenceDigest::from_bytes(b"acceptance catalog"),
        feature_corpus_digest: EvidenceDigest::from_bytes(b"feature corpus"),
        definitions: 57,
        executions: 85,
    }
}

#[test]
fn summary_round_trips_through_json() {
    let encoded = serde_json::to_string(&summary()).unwrap();
    assert_eq!(
        serde_json::from_str::<AcceptanceSummary>(&encoded).unwrap(),
        summary()
    );
}

#[test]
fn summary_rejects_an_unknown_field() {
    let mut value = serde_json::to_value(summary()).unwrap();
    value["scenarios"] = serde_json::json!(57);
    let error = serde_json::from_value::<AcceptanceSummary>(value).unwrap_err();
    assert!(error.to_string().contains("unknown field"), "{error}");
}

#[test]
fn summary_rejects_a_malformed_digest() {
    let mut value = serde_json::to_value(summary()).unwrap();
    value["acceptance_digest"] = serde_json::json!("sha256:not-hex");
    assert!(serde_json::from_value::<AcceptanceSummary>(value).is_err());
}

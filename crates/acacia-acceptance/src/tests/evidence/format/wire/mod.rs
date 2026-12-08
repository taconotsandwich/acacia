use std::path::Path;

use acacia_validation::{EvidenceDigest, MutationId, NegativeControlId, OracleId};
use serde_json::json;

use super::{
    capability::{WireCapabilityDecision, WireCapabilityFacts, WireCapabilityResult},
    control::{WireMutation, WireMutationOutcome, WireMutationSource, WireNegativeControl, WireNegativeControlAttempt},
    fixture::{WireArtifact, WireFixture, WireFixtureFile, WireFixtureSourceKind},
    observation::{WireObservationValueKind, WireValidatedObservation, validate_typed_observation_set},
    scalar::{WireBytes, WireCapability, canonical_relative_path},
    scenario::WireExecutionIdentity,
};

fn push_text(encoded: &mut Vec<u8>, value: &str) {
    push_field(encoded, value.as_bytes());
}

fn push_field(encoded: &mut Vec<u8>, value: &[u8]) {
    encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
    encoded.extend_from_slice(value);
}

fn canonical_digest<const N: usize>(domain: &str, fields: [&str; N]) -> EvidenceDigest {
    let mut encoded = Vec::new();
    push_text(&mut encoded, domain);
    for field in fields {
        push_text(&mut encoded, field);
    }
    EvidenceDigest::from_bytes(&encoded)
}

fn fixture_digest(file: &WireFixtureFile) -> EvidenceDigest {
    let mut encoded = Vec::new();
    push_field(&mut encoded, file.relative_path.as_bytes());
    push_field(&mut encoded, &file.permission_mode.to_be_bytes());
    let bytes = super::super::codec::decode_base64(&file.content.base64).unwrap();
    push_field(&mut encoded, &bytes);
    push_field(&mut encoded, &1_u64.to_be_bytes());
    EvidenceDigest::from_bytes(&encoded)
}

fn typed_observation(
    id: &str,
    unit: &str,
    expectation: serde_json::Value,
    authority: Option<serde_json::Value>,
    actual: u64,
    verdict: &str,
) -> WireValidatedObservation {
    serde_json::from_value(json!({
        "contract": {
            "observation_id": id,
            "requirement": "required",
            "unit": unit,
            "value_kind": "u64",
            "expectation": expectation,
            "authority": authority,
        },
        "actual": {"kind": "u64", "value": actual},
        "verdict": verdict,
    }))
    .unwrap()
}

fn timeout_control() -> (
    WireNegativeControl,
    WireExecutionIdentity,
    EvidenceDigest,
    EvidenceDigest,
) {
    let execution = WireExecutionIdentity {
        scenario_id: "wire-evidence-001".to_owned(),
        case_id: None,
    };
    let authority_digest = EvidenceDigest::from_bytes(b"authority");
    let policy_digest = EvidenceDigest::from_bytes(b"policy");
    let source_digest = EvidenceDigest::from_bytes(b"stimulus");
    let control_id = NegativeControlId::parse("control.wire-timeout").unwrap();
    let mutation_id = MutationId::parse("mutation.wire-timeout").unwrap();
    let mut attempt_bytes = Vec::new();
    for value in [
        "acacia-negative-control-attempt",
        execution.scenario_id.as_str(),
        "",
        authority_digest.as_str(),
        policy_digest.as_str(),
        control_id.as_str(),
        "not-observed",
    ] {
        push_text(&mut attempt_bytes, value);
    }
    attempt_bytes.extend_from_slice(&0_u64.to_be_bytes());
    let attempt_digest = EvidenceDigest::from_bytes(&attempt_bytes);
    let mutation_digest = canonical_digest(
        "acacia-validation-mutation-evidence",
        [
            mutation_id.as_str(),
            "control-stimulus",
            control_id.as_str(),
            source_digest.as_str(),
            attempt_digest.as_str(),
            "timeout",
        ],
    );
    let control = WireNegativeControl {
        control_id: control_id.clone(),
        mutation_id: mutation_id.clone(),
        oracle_id: OracleId::parse("oracle.wire-evidence").unwrap(),
        observation_id: "scenario.result".to_owned(),
        mutation: WireMutation {
            digest: mutation_digest,
            mutation_id,
            source: WireMutationSource::ControlStimulus {
                control_id: control_id.clone(),
                digest: source_digest,
            },
            oracle_input_digest: attempt_digest.clone(),
            outcome: WireMutationOutcome::Timeout,
        },
        attempt: WireNegativeControlAttempt {
            execution: execution.clone(),
            authority_digest: authority_digest.clone(),
            control_id,
            observations: None,
            artifacts: Vec::new(),
            attempt_digest,
        },
    };
    (control, execution, authority_digest, policy_digest)
}

#[test]
fn canonical_paths_reject_platform_specific_and_parent_forms() {
    assert_eq!(
        canonical_relative_path(Path::new("features/runtime.feature"), "test").unwrap(),
        "features/runtime.feature"
    );
    assert!(canonical_relative_path(Path::new("../runtime.feature"), "test").is_err());
    assert!(canonical_relative_path(Path::new(r"C:\runtime.feature"), "test").is_err());
    assert!(canonical_relative_path(Path::new(r"features\runtime.feature"), "test").is_err());
}

#[test]
fn unix_editor_host_capability_is_typed_and_closed_on_the_wire() {
    let requirement = crate::contract::runner_capability(crate::ScenarioCapability::UnixEditorHost);
    let mut decision = WireCapabilityDecision {
        capability: WireCapability::UnixEditorHost,
        environment_variable: requirement.environment_variable.to_owned(),
        required_value: requirement.required_value.to_owned(),
        result: WireCapabilityResult::Available {
            probe_id: "unix-editor-host".to_owned(),
            facts: WireCapabilityFacts::UnixEditorHost {
                operating_system: "macos".to_owned(),
                architecture: "aarch64".to_owned(),
            },
        },
    };
    assert!(decision.validate().is_ok());
    assert_eq!(
        serde_json::to_value(&decision).unwrap(),
        json!({
            "capability": "unix-editor-host",
            "environment_variable": "ACACIA_REQUIRE_UNIX_EDITOR_HOST",
            "required_value": "1",
            "result": {
                "status": "available",
                "probe_id": "unix-editor-host",
                "facts": {
                    "kind": "unix-editor-host",
                    "operating_system": "macos",
                    "architecture": "aarch64",
                },
            },
        })
    );

    decision.capability = WireCapability::Gpu;
    assert!(decision.validate().unwrap_err().contains("canonical mapping"));
    decision.environment_variable = crate::GPU_CAPABILITY_ENV.to_owned();
    assert!(decision.validate().unwrap_err().contains("different capability"));
}

#[test]
fn bytes_reject_unknown_fields_and_content_tampering() {
    let bytes = WireBytes::from_bytes(b"wire evidence");
    assert!(bytes.validate().is_ok());
    let mut encoded = serde_json::to_value(&bytes).unwrap();
    encoded.as_object_mut().unwrap().insert("extra".to_owned(), json!(true));
    assert!(serde_json::from_value::<WireBytes>(encoded).is_err());

    let mut tampered = bytes;
    tampered.byte_length += 1;
    assert!(tampered.validate().is_err());
}

#[test]
fn fixture_binds_name_inventory_mode_path_and_bytes_without_host_path() {
    let file = WireFixtureFile {
        relative_path: "src/main.acacia".to_owned(),
        permission_mode: 0o644,
        content: WireBytes::from_bytes(b"scene"),
    };
    let fixture = WireFixture {
        name: "wire_fixture".to_owned(),
        source_kind: WireFixtureSourceKind::Local,
        source_digest: fixture_digest(&file),
        files: vec![file],
    };

    assert!(fixture.validate().is_ok());
    assert!(!serde_json::to_string(&fixture).unwrap().contains("source_path"));

    let mut tampered = fixture;
    tampered.files[0].permission_mode = 0o755;
    assert!(tampered.validate().is_err());
}

#[test]
fn typed_verdict_is_rederived_from_its_contract() {
    let authority = Some(json!({
        "kind": "reviewed-literal",
        "source_digest": EvidenceDigest::from_bytes(b"reviewed"),
    }));
    let matching = typed_observation(
        "scenario.result",
        "count",
        json!({"kind": "exact", "expected": {"kind": "u64", "value": 3}}),
        authority.clone(),
        3,
        "match",
    );
    assert!(matching.validate().is_ok());
    assert!(matching.validate_typed_verdict(std::slice::from_ref(&matching)).is_ok());

    let forged = typed_observation(
        "scenario.result",
        "count",
        json!({"kind": "exact", "expected": {"kind": "u64", "value": 3}}),
        authority,
        3,
        "mismatch",
    );
    assert!(forged.validate_typed_verdict(std::slice::from_ref(&forged)).is_err());
}

#[test]
fn relational_observation_requires_matching_unit_and_value_kind() {
    let reference = typed_observation(
        "scenario.reference",
        "bytes",
        json!({"kind": "exact", "expected": {"kind": "u64", "value": 3}}),
        Some(json!({
            "kind": "reviewed-literal",
            "source_digest": EvidenceDigest::from_bytes(b"reviewed"),
        })),
        3,
        "match",
    );
    let relational = typed_observation(
        "scenario.result",
        "count",
        json!({
            "kind": "matches-observation",
            "reference_observation_id": "scenario.reference",
        }),
        None,
        3,
        "match",
    );

    assert!(
        relational
            .validate_typed_verdict(&[reference, relational.clone()])
            .unwrap_err()
            .contains("different unit or value kind")
    );
}

#[test]
fn relational_observation_contracts_reject_cycles() {
    let first = typed_observation(
        "scenario.first",
        "count",
        json!({
            "kind": "matches-observation",
            "reference_observation_id": "scenario.second",
        }),
        None,
        3,
        "match",
    );
    let second = typed_observation(
        "scenario.second",
        "count",
        json!({
            "kind": "matches-observation",
            "reference_observation_id": "scenario.first",
        }),
        None,
        3,
        "match",
    );

    assert!(
        validate_typed_observation_set(&[first, second], &[])
            .unwrap_err()
            .contains("cycle")
    );
}

#[test]
fn negative_control_recomputes_attempt_mutation_and_binding_digests() {
    let (control, execution, authority, policy) = timeout_control();
    assert!(control.validate(&execution, &authority, &policy).is_ok());

    let mut attempt_tamper = control.clone();
    attempt_tamper.attempt.attempt_digest = EvidenceDigest::from_bytes(b"tampered");
    assert!(
        attempt_tamper
            .validate(&execution, &authority, &policy)
            .unwrap_err()
            .contains("attempt digest")
    );

    let mut mutation_tamper = control.clone();
    mutation_tamper.mutation.digest = EvidenceDigest::from_bytes(b"tampered");
    assert!(
        mutation_tamper
            .validate(&execution, &authority, &policy)
            .unwrap_err()
            .contains("mutation digest")
    );

    let mut binding_tamper = control;
    binding_tamper.mutation.oracle_input_digest = EvidenceDigest::from_bytes(b"tampered");
    assert!(
        binding_tamper
            .validate(&execution, &authority, &policy)
            .unwrap_err()
            .contains("exact attempt digest")
    );
}

#[test]
fn negative_control_rejects_duplicate_artifact_logical_paths() {
    let (mut control, execution, authority, policy) = timeout_control();
    control.attempt.artifacts = vec![
        WireArtifact {
            artifact_id: "control.first".to_owned(),
            logical_path: "controls/output.bin".to_owned(),
            media_type: "application/octet-stream".to_owned(),
            content: WireBytes::from_bytes(b"first"),
        },
        WireArtifact {
            artifact_id: "control.second".to_owned(),
            logical_path: "controls/output.bin".to_owned(),
            media_type: "application/octet-stream".to_owned(),
            content: WireBytes::from_bytes(b"second"),
        },
    ];

    assert!(
        control
            .validate(&execution, &authority, &policy)
            .unwrap_err()
            .contains("unique logical paths")
    );
}

#[test]
fn wire_observation_value_kind_as_str_discriminates_attempt_digests() {
    assert_eq!(WireObservationValueKind::Bool.as_str(), "bool");
    assert_eq!(WireObservationValueKind::I64.as_str(), "i64");
    assert_eq!(WireObservationValueKind::U64.as_str(), "u64");
    assert_eq!(WireObservationValueKind::F32Bits.as_str(), "f32-bits");
    assert_eq!(WireObservationValueKind::F64Bits.as_str(), "f64-bits");
    assert_eq!(WireObservationValueKind::Text.as_str(), "text");
    assert_eq!(WireObservationValueKind::EvidenceDigest.as_str(), "evidence-digest");

    let (mut control, execution, authority, policy) = timeout_control();
    let observation = typed_observation(
        "scenario.result",
        "count",
        json!({ "kind": "exact", "expected": { "kind": "u64", "value": 1 } }),
        Some(json!({
            "kind": "reviewed-literal",
            "source_digest": EvidenceDigest::from_bytes(b"authority"),
        })),
        2,
        "mismatch",
    );
    let mut attempt_bytes = Vec::new();
    for value in [
        "acacia-negative-control-attempt",
        execution.scenario_id.as_str(),
        "",
        authority.as_str(),
        policy.as_str(),
        control.control_id.as_str(),
        "observed",
    ] {
        push_text(&mut attempt_bytes, value);
    }
    attempt_bytes.extend_from_slice(&1_u64.to_be_bytes());
    for value in ["scenario.result", "count", "u64", "2", "mismatch"] {
        push_text(&mut attempt_bytes, value);
    }
    attempt_bytes.extend_from_slice(&0_u64.to_be_bytes());
    let attempt_digest = EvidenceDigest::from_bytes(&attempt_bytes);
    control.attempt.observations = Some(vec![observation]);
    control.attempt.attempt_digest = attempt_digest.clone();
    control.mutation.outcome = WireMutationOutcome::Caught;
    control.mutation.oracle_input_digest = attempt_digest.clone();
    let source_digest = EvidenceDigest::from_bytes(b"stimulus");
    control.mutation.digest = canonical_digest(
        "acacia-validation-mutation-evidence",
        [
            control.mutation_id.as_str(),
            "control-stimulus",
            control.control_id.as_str(),
            source_digest.as_str(),
            attempt_digest.as_str(),
            "caught",
        ],
    );

    control.validate(&execution, &authority, &policy).unwrap();
}

use super::*;
use acacia_asset::{
    ImportPrimaryInput, ImportRole, ImporterActionIdentity, ImporterImplementation, ImporterSettings, hash_bytes,
};

#[test]
fn process_failures_retain_kind_cleanup_and_output_across_the_wire() {
    for (process_kind, import_kind) in [
        (ProcessRunErrorKind::Canceled, ImportFailureKind::Canceled),
        (ProcessRunErrorKind::Deadline, ImportFailureKind::TimedOut),
        (ProcessRunErrorKind::Spawn, ImportFailureKind::ImporterUnavailable),
        (ProcessRunErrorKind::Capture, ImportFailureKind::ImporterUnavailable),
        (ProcessRunErrorKind::Wait, ImportFailureKind::ImporterUnavailable),
        (ProcessRunErrorKind::Descendants, ImportFailureKind::ImporterUnavailable),
    ] {
        let mut process =
            acacia_process_supervisor::check_cancellation("importer compiler stopped", None, &|| true).unwrap_err();
        process.kind = process_kind;
        process.cleanup_complete = false;
        process.stdout = b"compiler progress".to_vec();
        process.stderr = b"cleanup diagnostic".to_vec();
        let failure = ImportFailure::new(
            ImportFailurePhase::Preparation,
            ImportFailureKind::ImporterUnavailable,
            ImportTarget::default(),
            ImportFailureContext::Project {
                project_root: "/authored".into(),
            },
            process.to_string(),
        )
        .unwrap()
        .with_process(process.clone());
        let encoded = serde_json::to_vec(&failure).unwrap();
        let decoded: ImportFailure = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(decoded.kind(), import_kind);
        assert_eq!(decoded.process(), Some(&process));
        assert_eq!(decoded.into_process().unwrap(), process);
        let mut mismatched = serde_json::to_value(&failure).unwrap();
        mismatched["kind"] = serde_json::json!("invalid_output");
        assert!(serde_json::from_value::<ImportFailure>(mismatched).is_err());
    }
}

#[test]
fn wire_round_trip_preserves_structured_fields() {
    let failure = ImportFailure::new(
        ImportFailurePhase::Execution,
        ImportFailureKind::ImporterRejected,
        ImportTarget::default(),
        ImportFailureContext::Source {
            source_path: "assets/model.glb".to_string(),
            source_key: None,
            asset_id: None,
            importer_id: Some("gltf".to_string()),
        },
        "decoder rejected input",
    )
    .unwrap();

    let encoded = serde_json::to_value(&failure).unwrap();
    assert_eq!(encoded["phase"], "execution");
    assert_eq!(encoded["kind"], "importer_rejected");
    assert!(encoded.get("target").is_some());
    assert_eq!(encoded["context"]["scope"], "source");
    assert!(encoded.get("field").is_none());

    let decoded: ImportFailure = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, failure);

    let failure = failure.with_field("frames[2].sprite");
    let encoded = serde_json::to_value(&failure).unwrap();
    assert_eq!(encoded["field"], "frames[2].sprite");
    let decoded: ImportFailure = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded.field(), Some("frames[2].sprite"));
    assert_eq!(decoded, failure);
}

#[test]
fn timeout_failure_kind_uses_its_exact_wire_value() {
    let encoded = serde_json::to_value(ImportFailureKind::TimedOut).unwrap();

    assert_eq!(encoded, serde_json::json!("timed_out"));
    assert_eq!(
        serde_json::from_value::<ImportFailureKind>(encoded).unwrap(),
        ImportFailureKind::TimedOut
    );
    assert_eq!(ImportFailureKind::TimedOut.as_str(), "timed_out");
}

#[test]
fn wire_contract_rejects_unknown_fields() {
    let encoded = serde_json::json!({
        "phase": "analysis",
        "kind": "invalid_input",
        "target": ImportTarget::default(),
        "context": {
            "scope": "project",
            "project_root": "/project"
        },
        "message": "bad source",
        "detail": "unexpected field"
    });

    assert!(serde_json::from_value::<ImportFailure>(encoded).is_err());
}

#[test]
fn wire_contract_rejects_empty_and_noncanonical_context_fields() {
    let invalid_messages = [
        serde_json::json!({
            "phase": "analysis",
            "kind": "invalid_input",
            "target": ImportTarget::default(),
            "context": {
                "scope": "project",
                "project_root": "/project"
            },
            "message": ""
        }),
        serde_json::json!({
            "phase": "analysis",
            "kind": "importer_unavailable",
            "target": ImportTarget::default(),
            "context": {
                "scope": "importer",
                "importer_id": "Bad Importer"
            },
            "message": "unknown importer"
        }),
        serde_json::json!({
            "phase": "preparation",
            "kind": "invalid_input",
            "target": ImportTarget::default(),
            "context": {
                "scope": "source",
                "source_path": "",
                "source_key": null,
                "asset_id": null,
                "importer_id": null
            },
            "message": "empty source"
        }),
    ];

    for encoded in invalid_messages {
        assert!(serde_json::from_value::<ImportFailure>(encoded).is_err());
    }
}

#[test]
fn action_context_requires_the_exact_failure_target() {
    let action_target = ImportTarget::default();
    let source_key = AssetKey::project("assets/model.glb").unwrap();
    let primary = ImportPrimaryInput::new(source_key.deterministic_id(), source_key, hash_bytes(b"model")).unwrap();
    let importer = ImporterActionIdentity::new(
        "gltf",
        "gltf-v1",
        "model",
        "acacia-rendering3d",
        "acacia-test-engine",
        ImporterImplementation::BuiltIn,
    )
    .unwrap();
    let action = ImportActionIdentity::new(
        primary,
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        action_target,
        importer,
    )
    .unwrap();
    let other_target = ImportTarget::standard("android", ImportRole::Client).unwrap();

    assert_eq!(
        ImportFailure::new(
            ImportFailurePhase::Execution,
            ImportFailureKind::InvalidOutput,
            other_target,
            ImportFailureContext::Action {
                source_path: "/project/assets/model.glb".to_string(),
                action: Box::new(action),
            },
            "wrong target",
        )
        .unwrap_err(),
        ImportFailureContractError::ActionTargetMismatch
    );
}

fn source_failure(message: &str) -> ImportFailure {
    ImportFailure::new(
        ImportFailurePhase::Execution,
        ImportFailureKind::ImporterRejected,
        ImportTarget::default(),
        ImportFailureContext::Source {
            source_path: "assets/clip.anim".to_string(),
            source_key: None,
            asset_id: None,
            importer_id: Some("animation-clip".to_string()),
        },
        message,
    )
    .unwrap()
}

#[test]
fn first_attempt_crosses_the_wire_and_ends_the_message() {
    let first = source_failure("skeleton does not decode");
    let plain = source_failure("clip track is malformed");
    let retried = plain.clone().with_first_attempt(first.clone());

    assert_eq!(plain.first_attempt(), None);
    assert_eq!(retried.first_attempt(), Some(&first));
    assert_ne!(retried, plain);
    assert_eq!(retried.message(), plain.message());
    assert_eq!(
        retried.to_string(),
        format!(
            "{plain}; its import cache was cleared and it was imported again from source, which failed too; \
             first attempt: {first}"
        )
    );

    assert!(serde_json::to_value(&plain).unwrap().get("first_attempt").is_none());
    let encoded = serde_json::to_value(&retried).unwrap();
    assert_eq!(encoded["first_attempt"]["message"], "skeleton does not decode");
    let decoded: ImportFailure = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, retried);
}

#[test]
fn with_first_attempt_keeps_the_earliest_failure() {
    let earliest = source_failure("skeleton does not decode");
    let second = source_failure("clip track is malformed").with_first_attempt(earliest.clone());
    let third = source_failure("clip track is still malformed").with_first_attempt(second);

    assert_eq!(third.first_attempt(), Some(&earliest));
    assert_eq!(third.first_attempt().and_then(ImportFailure::first_attempt), None);
}

#[test]
fn wire_contract_rejects_a_nested_first_attempt() {
    let mut encoded = serde_json::to_value(
        source_failure("clip track is malformed").with_first_attempt(source_failure("skeleton does not decode")),
    )
    .unwrap();
    encoded["first_attempt"]["first_attempt"] = serde_json::to_value(source_failure("older")).unwrap();

    let error = serde_json::from_value::<ImportFailure>(encoded).unwrap_err();
    assert!(
        error
            .to_string()
            .contains(&ImportFailureContractError::NestedFirstAttempt.to_string()),
        "{error}"
    );
}

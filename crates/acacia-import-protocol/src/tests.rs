use super::*;
use acacia_asset::{
    ImportAnalysis, ImportAnalyzeRequest, ImportValidateSettingsRequest, ImporterSettings,
};

fn token(byte: u8) -> SessionToken {
    SessionToken::new([byte; 32])
}

#[test]
fn hello_requires_exact_identity_token_and_pid() {
    let expected = token(7);
    WorkerHello::new(expected.clone(), 42)
        .validate(&expected, 42)
        .unwrap();

    let mut wrong_identity = WorkerHello::new(expected.clone(), 42);
    wrong_identity.protocol_identity.push_str(".other");
    assert!(matches!(
        wrong_identity.validate(&expected, 42),
        Err(HelloError::ProtocolIdentity { .. })
    ));
    assert_eq!(
        WorkerHello::new(token(8), 42).validate(&expected, 42),
        Err(HelloError::SessionToken)
    );
    assert_eq!(
        WorkerHello::new(expected.clone(), 41).validate(&expected, 42),
        Err(HelloError::ProcessId {
            expected: 42,
            actual: 41
        })
    );
}

#[test]
fn frames_after_hello_roundtrip_without_negotiation() {
    let frame = CoordinatorFrame::Invoke(ImporterInvocation {
        request_id: 12,
        importer_id: "image".to_string(),
        request: ImporterRequest::ValidateSettings(ImportValidateSettingsRequest {
            settings: ImporterSettings::empty(),
        }),
    });
    let mut encoded = Vec::new();
    write_coordinator_frame(&mut encoded, &frame).unwrap();
    assert_eq!(
        read_coordinator_frame(&mut encoded.as_slice()).unwrap(),
        frame
    );
}

#[test]
fn completed_failure_frame_roundtrips_the_canonical_failure() {
    let failure = ImportFailure::new(
        ImportFailurePhase::Execution,
        ImportFailureKind::ImporterRejected,
        ImportTarget::default(),
        ImportFailureContext::Source {
            source_path: "/project/assets/model.fbx".to_string(),
            source_key: Some(acacia_asset::AssetKey::project("assets/model.fbx").unwrap()),
            asset_id: None,
            importer_id: Some("fbx".to_string()),
        },
        "decoder rejected input",
    )
    .unwrap();
    let display = failure.to_string();
    let frame = WorkerFrame::Completed(ImporterCompletion {
        request_id: 41,
        outcome: ImporterInvocationOutcome::Failed(failure),
    });

    let mut encoded = Vec::new();
    write_worker_frame(&mut encoded, &frame).unwrap();
    let decoded = read_worker_frame(&mut encoded.as_slice()).unwrap();

    assert_eq!(decoded, frame);
    let WorkerFrame::Completed(ImporterCompletion {
        outcome: ImporterInvocationOutcome::Failed(decoded),
        ..
    }) = decoded
    else {
        panic!("completed failure frame changed shape");
    };
    assert_eq!(decoded.to_string(), display);
}

#[test]
fn initialization_requires_canonical_sorted_packages_and_bound_artifacts() {
    let artifact = NativeImporterArtifact::new(
        "model-import",
        "model-package",
        "/plugins/model.dylib",
        Sha256Digest::from_bytes([4; 32]),
    )
    .unwrap();
    let initialization = WorkerInitialization::new(
        ImportTarget::default(),
        vec!["core-package".to_string(), "model-package".to_string()],
        vec![artifact.clone()],
    )
    .unwrap();

    assert_eq!(initialization.packages()[1], "model-package");
    assert_eq!(
        initialization.native_importers()[0].sha256(),
        &Sha256Digest::from_bytes([4; 32])
    );
    assert!(matches!(
        WorkerInitialization::new(
            ImportTarget::default(),
            vec!["model-package".to_string(), "core-package".to_string()],
            vec![artifact.clone()],
        ),
        Err(WorkerInitializationError::UnsortedPackages { .. })
    ));
    assert!(matches!(
        WorkerInitialization::new(
            ImportTarget::default(),
            vec!["core-package".to_string()],
            vec![artifact],
        ),
        Err(WorkerInitializationError::ArtifactPackageNotEnabled { .. })
    ));
}

#[test]
fn initialization_rejects_duplicate_artifact_identity_and_path() {
    let artifact = NativeImporterArtifact::new(
        "model-import",
        "model-package",
        "/plugins/model.dylib",
        Sha256Digest::from_bytes([4; 32]),
    )
    .unwrap();
    let duplicate_key = NativeImporterArtifact::new(
        "model-import",
        "model-package",
        "/plugins/model-copy.dylib",
        Sha256Digest::from_bytes([5; 32]),
    )
    .unwrap();
    assert!(matches!(
        WorkerInitialization::new(
            ImportTarget::default(),
            vec!["model-package".to_string()],
            vec![artifact.clone(), duplicate_key],
        ),
        Err(WorkerInitializationError::DuplicateArtifact { .. })
    ));

    let duplicate_path = NativeImporterArtifact::new(
        "other-import",
        "model-package",
        "/plugins/model.dylib",
        Sha256Digest::from_bytes([6; 32]),
    )
    .unwrap();
    assert!(matches!(
        WorkerInitialization::new(
            ImportTarget::default(),
            vec!["model-package".to_string()],
            vec![artifact, duplicate_path],
        ),
        Err(WorkerInitializationError::DuplicateArtifactPath { .. })
    ));
}

#[test]
fn initialization_wire_requires_artifact_digest() {
    let encoded = br#"{
        "artifact_key":"model-import",
        "package":"model-package",
        "library_path":"/plugins/model.dylib"
    }"#;
    assert!(serde_json::from_slice::<NativeImporterArtifact>(encoded).is_err());
}

#[test]
fn ready_requires_worker_build_identity() {
    assert_eq!(
        WorkerReady::new(ImporterCatalog::empty(), "").unwrap_err(),
        WorkerReadyError::EmptyBuildIdentity
    );
    let ready = WorkerReady::new(ImporterCatalog::empty(), "worker-build-42").unwrap();
    assert_eq!(ready.worker_build_identity(), "worker-build-42");
}

#[test]
fn action_payload_codecs_are_unframed_and_strict() {
    let request = ImporterRequest::ValidateSettings(ImportValidateSettingsRequest {
        settings: ImporterSettings::empty(),
    });
    let encoded_request = encode_importer_request(&request).unwrap();
    assert_eq!(decode_importer_request(&encoded_request).unwrap(), request);

    let response = ImporterResponse::SettingsValidated;
    let encoded_response = encode_importer_response(&response).unwrap();
    assert_eq!(
        decode_importer_response(&encoded_response).unwrap(),
        response
    );

    let mut trailing = encoded_request;
    trailing.extend_from_slice(b"{}");
    assert!(matches!(
        decode_importer_request(&trailing),
        Err(FrameError::Decode(_))
    ));
}

#[test]
fn operation_match_accepts_only_the_response_for_the_invoked_action() {
    let source_key = acacia_asset::AssetKey::project("assets/model.fbx").unwrap();
    let asset_id = source_key.deterministic_id();
    let request = ImporterRequest::Analyze(
        ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            "/project/assets/model.fbx",
            "/project",
            ImporterSettings::empty(),
            ImportTarget::default(),
            [(source_key, asset_id)].into_iter().collect(),
        )
        .unwrap(),
    );
    let response = ImporterResponse::Analyzed(ImportAnalysis::new("model-v1").unwrap());
    validate_operation_match(&request, &response).unwrap();

    assert_eq!(
        validate_operation_match(&request, &ImporterResponse::SettingsValidated).unwrap_err(),
        OperationMismatchError {
            request: "analyze",
            response: "settings_validated"
        }
    );
}

#[test]
fn token_debug_output_is_redacted() {
    assert_eq!(format!("{:?}", token(9)), "SessionToken([REDACTED])");
}

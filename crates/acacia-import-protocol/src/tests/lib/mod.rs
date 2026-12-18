use super::*;
use acacia_asset::{
    ImportAnalysis, ImportAnalyzeRequest, ImportStage, ImportValidateSettingsRequest, ImporterCatalogEntry,
    ImporterDeclaration, ImporterImplementation, ImporterMetadata, ImporterSettings, ImporterSettingsSchema,
    RuntimeRole,
};

fn token(byte: u8) -> SessionToken {
    SessionToken::new([byte; 32])
}

fn catalog_entry(
    id: &str,
    package: &str,
    extension: &str,
    engine_identity: &str,
    implementation: ImporterImplementation,
) -> ImporterCatalogEntry {
    ImporterCatalogEntry::new(
        ImporterDeclaration::new(
            ImporterMetadata::new(id, "1", package, [extension], ImportStage::Source),
            ImporterSettingsSchema::empty(),
        )
        .unwrap(),
        implementation,
        engine_identity,
    )
    .unwrap()
}

#[test]
fn hello_requires_exact_identity_token_and_pid() {
    let expected = token(7);
    WorkerHello::new(expected.clone(), 42).validate(&expected, 42).unwrap();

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
    let frame = CoordinatorFrame::Invoke(Box::new(
        ImporterInvocation::new(
            12,
            "image",
            ImporterRequest::ValidateSettings(ImportValidateSettingsRequest {
                settings: ImporterSettings::empty(),
            }),
        )
        .unwrap(),
    ));
    let mut encoded = Vec::new();
    write_coordinator_frame(&mut encoded, &frame).unwrap();
    assert_eq!(read_coordinator_frame(&mut encoded.as_slice()).unwrap(), frame);
}

#[test]
fn a_cancel_frame_roundtrips_with_its_request_id() {
    let frame = CoordinatorFrame::Cancel { request_id: 37 };
    let mut encoded = Vec::new();

    write_coordinator_frame(&mut encoded, &frame).unwrap();

    assert_eq!(read_coordinator_frame(&mut encoded.as_slice()).unwrap(), frame);
}

#[test]
fn invocation_requires_nonzero_id_and_canonical_importer_id() {
    let request = || {
        ImporterRequest::ValidateSettings(ImportValidateSettingsRequest {
            settings: ImporterSettings::empty(),
        })
    };

    assert_eq!(
        ImporterInvocation::new(0, "image", request()).unwrap_err(),
        ImporterInvocationError::ZeroRequestId
    );
    assert_eq!(
        ImporterInvocation::new(1, "Image", request()).unwrap_err(),
        ImporterInvocationError::MalformedImporterId {
            importer_id: "Image".to_string()
        }
    );

    let invocation = ImporterInvocation::new(9, "image", request()).unwrap();
    assert_eq!(invocation.request_id(), 9);
    assert_eq!(invocation.importer_id(), "image");
    assert!(matches!(invocation.request(), ImporterRequest::ValidateSettings(_)));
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
fn progress_frame_roundtrips_with_its_request_id_and_update() {
    let frame = WorkerFrame::Progress {
        request_id: 17,
        update: ImportProgressUpdate::new("transcoding", 12, Some(40)).unwrap(),
    };

    let mut encoded = Vec::new();
    write_worker_frame(&mut encoded, &frame).unwrap();

    assert_eq!(read_worker_frame(&mut encoded.as_slice()).unwrap(), frame);
}

#[test]
fn initialization_requires_exact_engine_identity_and_sorted_engine_packages() {
    let artifact = NativeImporterArtifact::new(
        "model-import",
        "model-package",
        RuntimeRole::Client,
        "/plugins/model.dylib",
        Sha256Digest::from_bytes([4; 32]),
    )
    .unwrap();
    let initialization = WorkerInitialization::new(
        "engine-build-42",
        ImportTarget::default(),
        vec!["core-package".to_string(), "render-package".to_string()],
        vec![artifact.clone()],
    )
    .unwrap();

    assert_eq!(initialization.engine_identity(), "engine-build-42");
    assert_eq!(initialization.engine_packages()[1], "render-package");
    assert_eq!(
        initialization.native_importers()[0].sha256(),
        &Sha256Digest::from_bytes([4; 32])
    );
    assert!(matches!(
        WorkerInitialization::new(
            "engine-build-42",
            ImportTarget::default(),
            vec!["render-package".to_string(), "core-package".to_string()],
            vec![artifact.clone()],
        ),
        Err(WorkerInitializationError::UnsortedEnginePackages { .. })
    ));
    assert_eq!(
        WorkerInitialization::new(
            " engine-build-42 ",
            ImportTarget::default(),
            vec!["core-package".to_string()],
            vec![artifact],
        )
        .unwrap_err(),
        WorkerInitializationError::NonCanonicalEngineIdentity
    );
}

#[test]
fn initialization_rejects_duplicate_artifact_identity_and_path() {
    let artifact = NativeImporterArtifact::new(
        "model-import",
        "model-package",
        RuntimeRole::Client,
        "/plugins/model.dylib",
        Sha256Digest::from_bytes([4; 32]),
    )
    .unwrap();
    let duplicate_key = NativeImporterArtifact::new(
        "model-import",
        "model-package",
        RuntimeRole::Client,
        "/plugins/model-copy.dylib",
        Sha256Digest::from_bytes([5; 32]),
    )
    .unwrap();
    assert!(matches!(
        WorkerInitialization::new(
            "engine-build-42",
            ImportTarget::default(),
            Vec::new(),
            vec![artifact.clone(), duplicate_key],
        ),
        Err(WorkerInitializationError::DuplicateArtifact { .. })
    ));

    let duplicate_path = NativeImporterArtifact::new(
        "other-import",
        "model-package",
        RuntimeRole::Client,
        "/plugins/model.dylib",
        Sha256Digest::from_bytes([6; 32]),
    )
    .unwrap();
    assert!(matches!(
        WorkerInitialization::new(
            "engine-build-42",
            ImportTarget::default(),
            Vec::new(),
            vec![artifact, duplicate_path],
        ),
        Err(WorkerInitializationError::DuplicateArtifactPath { .. })
    ));

    let duplicate_provenance = NativeImporterArtifact::new(
        "other-import",
        "model-package",
        RuntimeRole::Client,
        "/plugins/model-copy.dylib",
        Sha256Digest::from_bytes([4; 32]),
    )
    .unwrap();
    assert!(matches!(
        WorkerInitialization::new(
            "engine-build-42",
            ImportTarget::default(),
            Vec::new(),
            vec![
                NativeImporterArtifact::new(
                    "model-import",
                    "model-package",
                    RuntimeRole::Client,
                    "/plugins/model.dylib",
                    Sha256Digest::from_bytes([4; 32]),
                )
                .unwrap(),
                duplicate_provenance,
            ],
        ),
        Err(WorkerInitializationError::DuplicateArtifactProvenance { .. })
    ));
}

#[test]
fn initialization_binds_native_artifact_role_to_the_exact_target() {
    let artifact = NativeImporterArtifact::new(
        "model-import",
        "model-package",
        RuntimeRole::Client,
        "/plugins/model.dylib",
        Sha256Digest::from_bytes([4; 32]),
    )
    .unwrap();
    let server_target = ImportTarget::standard("linux", acacia_asset::ImportRole::Server).unwrap();

    assert!(matches!(
        WorkerInitialization::new("engine-build-42", server_target, Vec::new(), vec![artifact],),
        Err(WorkerInitializationError::ArtifactRoleTargetMismatch { .. })
    ));
}

#[test]
fn a_native_artifact_serves_the_import_roles_that_run_its_runtime() {
    use acacia_asset::ImportRole;

    for host_role in [RuntimeRole::Client, RuntimeRole::Server] {
        let artifact = NativeImporterArtifact::new(
            "model-import",
            "model-package",
            host_role,
            "/plugins/model.dylib",
            Sha256Digest::from_bytes([4; 32]),
        )
        .unwrap();
        for import_role in [ImportRole::Editor, ImportRole::Client, ImportRole::Server] {
            let target = ImportTarget::standard("linux", import_role).unwrap();
            let initialization =
                WorkerInitialization::new("engine-build-42", target, Vec::new(), vec![artifact.clone()]);
            if import_role.runtime_role() == host_role {
                initialization.unwrap();
            } else {
                assert_eq!(
                    initialization.unwrap_err(),
                    WorkerInitializationError::ArtifactRoleTargetMismatch {
                        artifact_key: "model-import".to_string(),
                        host_role: host_role.as_str(),
                        target_role: import_role.as_str(),
                    }
                );
            }
        }
    }
}

#[test]
fn native_artifact_host_roles_keep_their_lowercase_wire_names() {
    let digest = Sha256Digest::from_bytes([4; 32]);
    for (host_role, name) in [(RuntimeRole::Client, "client"), (RuntimeRole::Server, "server")] {
        let encoded = format!(
            concat!(
                r#"{{"artifact_key":"model-import","package":"model-package","host_role":"{name}","#,
                r#""library_path":"/plugins/model.dylib","sha256":"{digest}"}}"#,
            ),
            name = name,
            digest = digest,
        );
        let artifact = serde_json::from_str::<NativeImporterArtifact>(&encoded).unwrap();
        assert_eq!(artifact.host_role(), host_role);
        assert_eq!(serde_json::to_string(&artifact).unwrap(), encoded);
    }
}

#[test]
fn native_artifact_paths_are_absolute_and_control_free() {
    assert!(matches!(
        NativeImporterArtifact::new(
            "model-import",
            "model-package",
            RuntimeRole::Client,
            "plugins/model.dylib",
            Sha256Digest::from_bytes([4; 32]),
        ),
        Err(WorkerInitializationError::NonAbsoluteArtifactPath { .. })
    ));
    assert!(matches!(
        NativeImporterArtifact::new(
            "model-import",
            "model-package",
            RuntimeRole::Client,
            "/plugins/model\n.dylib",
            Sha256Digest::from_bytes([4; 32]),
        ),
        Err(WorkerInitializationError::ArtifactPathContainsControl { .. })
    ));
}

#[test]
fn initialization_wire_requires_artifact_digest() {
    let encoded = br#"{
        "artifact_key":"model-import",
        "package":"model-package",
        "host_role":"client",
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
fn ready_catalog_provenance_matches_exact_worker_initialization() {
    let native_digest = Sha256Digest::from_bytes([4; 32]);
    let initialization = WorkerInitialization::new(
        "engine-build-42",
        ImportTarget::default(),
        vec!["core-package".to_string()],
        vec![
            NativeImporterArtifact::new(
                "model-import",
                "model-package",
                RuntimeRole::Client,
                "/plugins/model.dylib",
                native_digest.clone(),
            )
            .unwrap(),
        ],
    )
    .unwrap();
    let ready = WorkerReady::new(
        ImporterCatalog::new(vec![
            catalog_entry(
                "image",
                "core-package",
                "png",
                "engine-build-42",
                ImporterImplementation::BuiltIn,
            ),
            catalog_entry(
                "model",
                "model-package",
                "fbx",
                "engine-build-42",
                ImporterImplementation::Native {
                    library_sha256: native_digest,
                },
            ),
        ])
        .unwrap(),
        "worker-build-42",
    )
    .unwrap();

    ready.validate_catalog_provenance(&initialization).unwrap();
}

#[test]
fn ready_catalog_keeps_out_the_script_crates_the_host_named() {
    let crates = vec![AssetKey::project("assets/scripts/rust").unwrap()];
    let initialization = WorkerInitialization::new("engine-build-42", ImportTarget::default(), Vec::new(), Vec::new())
        .unwrap()
        .with_script_crates(crates.clone());
    let initialization: WorkerInitialization =
        serde_json::from_slice(&serde_json::to_vec(&initialization).unwrap()).unwrap();
    assert_eq!(initialization.script_crates(), crates);

    let scoped = WorkerReady::new(
        ImporterCatalog::empty().with_script_crates(crates).unwrap(),
        "worker-build-42",
    )
    .unwrap();
    scoped.validate_catalog_provenance(&initialization).unwrap();
    let unscoped = WorkerReady::new(ImporterCatalog::empty(), "worker-build-42").unwrap();
    assert!(matches!(
        unscoped.validate_catalog_provenance(&initialization),
        Err(WorkerCatalogProvenanceError::ScriptCrates { .. })
    ));
}

#[test]
fn ready_catalog_provenance_rejects_wrong_engine_package_and_native_artifact() {
    let initialization = WorkerInitialization::new(
        "engine-build-42",
        ImportTarget::default(),
        vec!["core-package".to_string()],
        vec![
            NativeImporterArtifact::new(
                "model-import",
                "model-package",
                RuntimeRole::Client,
                "/plugins/model.dylib",
                Sha256Digest::from_bytes([4; 32]),
            )
            .unwrap(),
        ],
    )
    .unwrap();

    for (entry, expected) in [
        (
            catalog_entry(
                "image",
                "core-package",
                "png",
                "other-engine",
                ImporterImplementation::BuiltIn,
            ),
            WorkerCatalogProvenanceError::EngineIdentity {
                importer_id: "image".to_string(),
                expected: "engine-build-42".to_string(),
                actual: "other-engine".to_string(),
            },
        ),
        (
            catalog_entry(
                "image",
                "render-package",
                "png",
                "engine-build-42",
                ImporterImplementation::BuiltIn,
            ),
            WorkerCatalogProvenanceError::UndeclaredEnginePackage {
                importer_id: "image".to_string(),
                package: "render-package".to_string(),
            },
        ),
        (
            catalog_entry(
                "model",
                "model-package",
                "fbx",
                "engine-build-42",
                ImporterImplementation::Native {
                    library_sha256: Sha256Digest::from_bytes([5; 32]),
                },
            ),
            WorkerCatalogProvenanceError::UndeclaredNativeArtifact {
                importer_id: "model".to_string(),
                package: "model-package".to_string(),
                library_sha256: Sha256Digest::from_bytes([5; 32]),
            },
        ),
    ] {
        let ready = WorkerReady::new(ImporterCatalog::new(vec![entry]).unwrap(), "worker-build-42").unwrap();
        let error = ready.validate_catalog_provenance(&initialization).unwrap_err();
        assert_eq!(error, expected);
    }

    assert!(matches!(
        WorkerReady::new(ImporterCatalog::empty(), "worker-build-42")
            .unwrap()
            .validate_catalog_provenance(&initialization),
        Err(WorkerCatalogProvenanceError::MissingNativeArtifact { .. })
    ));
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
    assert_eq!(decode_importer_response(&encoded_response).unwrap(), response);

    let mut trailing = encoded_request;
    trailing.extend_from_slice(b"{}");
    assert!(matches!(decode_importer_request(&trailing), Err(FrameError::Decode(_))));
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
fn failed_response_must_match_the_active_request() {
    let target = ImportTarget::default();
    let source_key = acacia_asset::AssetKey::project("assets/model.fbx").unwrap();
    let asset_id = source_key.deterministic_id();
    let analyze = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        "/project/assets/model.fbx",
        "/project",
        ImporterSettings::empty(),
        target.clone(),
        [(source_key.clone(), asset_id)].into_iter().collect(),
    )
    .unwrap();
    let request = ImporterRequest::Analyze(analyze);
    let matching = ImportFailure::new(
        ImportFailurePhase::Analysis,
        ImportFailureKind::InvalidOutput,
        target.clone(),
        ImportFailureContext::Source {
            source_path: "/project/assets/model.fbx".to_string(),
            source_key: Some(source_key.clone()),
            asset_id: Some(asset_id),
            importer_id: Some("fbx".to_string()),
        },
        "invalid analysis",
    )
    .unwrap();
    validate_failure_match("fbx", &request, &target, &matching).unwrap();

    let wrong_importer = ImportFailure::new(
        ImportFailurePhase::Analysis,
        ImportFailureKind::InvalidOutput,
        target.clone(),
        ImportFailureContext::Source {
            source_path: "/project/assets/model.fbx".to_string(),
            source_key: Some(source_key),
            asset_id: Some(asset_id),
            importer_id: Some("gltf".to_string()),
        },
        "failure from another request",
    )
    .unwrap();
    assert_eq!(
        validate_failure_match("fbx", &request, &target, &wrong_importer).unwrap_err(),
        ImportFailureMatchError::Context
    );

    let retried = matching.with_first_attempt(wrong_importer);
    assert_eq!(
        validate_failure_match("fbx", &request, &target, &retried).unwrap_err(),
        ImportFailureMatchError::Context
    );
}

#[test]
fn token_debug_output_is_redacted() {
    assert_eq!(format!("{:?}", token(9)), "SessionToken([REDACTED])");
}

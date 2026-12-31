use super::*;

mod dependency_objects;

fn source_key() -> AssetKey {
    AssetKey::project("source.bin").unwrap()
}

fn analyze_request(
    source_id: AssetId,
    source_path: &str,
    reference: Option<(String, AssetId)>,
) -> ImportAnalyzeRequest {
    let source_key = source_key();
    let mut asset_ids_by_key = BTreeMap::from([(source_key.clone(), source_id)]);
    if let Some((key, asset_id)) = &reference {
        asset_ids_by_key.insert(AssetKey::parse(key).unwrap(), *asset_id);
    }
    ImportAnalyzeRequest::new(
        source_id,
        source_key,
        source_path,
        "/project/assets",
        ImporterSettings::empty(),
        ImportTarget::default(),
        asset_ids_by_key,
    )
    .unwrap()
}

fn action_identity(source_id: AssetId, dependencies: Vec<ImportAssetDependency>) -> ImportActionIdentity {
    ImportActionIdentity::new(
        ImportPrimaryInput::new(source_id, source_key(), crate::hash_bytes(b"source")).unwrap(),
        Vec::new(),
        dependencies,
        ImporterSettings::empty(),
        ImportTarget::default(),
        ImporterActionIdentity::new(
            "test",
            "algorithm",
            "default",
            "acacia-asset",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap()
}

fn execute_request(source_id: AssetId, source_path: &str) -> ImportExecuteRequest {
    ImportExecuteRequest::new(
        action_identity(source_id, Vec::new()),
        source_path,
        "/tmp/output",
        "/project/assets",
    )
    .unwrap()
}

#[test]
fn analyze_request_carries_the_complete_canonical_project_context() {
    let source_id = AssetId::new();
    let dependency = AssetId::new();
    let reference = "project://assets/dependency.bin".to_owned();
    let request = analyze_request(
        source_id,
        "/project/assets/source.bin",
        Some((reference.clone(), dependency)),
    );

    assert_eq!(request.asset_id(), source_id);
    assert_eq!(request.source_key().as_str(), "project://assets/source.bin");
    assert_eq!(request.source_path(), "/project/assets/source.bin");
    assert_eq!(request.asset_root(), "/project/assets");
    assert_eq!(request.resolve_asset_reference(&reference), Some(dependency));
}

#[test]
fn analyze_request_rejects_non_project_source_before_importer_dispatch() {
    let source_id = AssetId::new();
    let source_key = AssetKey::package("example", "source.bin").unwrap();
    let result = ImportAnalyzeRequest::new(
        source_id,
        source_key.clone(),
        "/packages/example/source.bin",
        "/project/assets",
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(source_key, source_id)]),
    );

    assert!(matches!(
        result,
        Err(ImportAnalyzeRequestError::SourceNotProject { .. })
    ));
}

#[test]
fn analyze_request_deserialization_rejects_non_project_source() {
    let source_id = AssetId::new();
    let source_key = AssetKey::package("example", "source.bin").unwrap();
    let fields = ImportAnalyzeRequestFields {
        asset_id: source_id,
        source_key: source_key.clone(),
        source_path: "/packages/example/source.bin".to_owned(),
        asset_root: "/project/assets".to_owned(),
        settings: ImporterSettings::empty(),
        target: ImportTarget::default(),
        asset_ids_by_key: BTreeMap::from([(source_key, source_id)]),
    };
    let encoded = serde_json::to_vec(&fields).unwrap();

    assert!(serde_json::from_slice::<ImportAnalyzeRequest>(&encoded).is_err());
}

#[test]
fn analysis_resolves_subassets_from_their_canonical_source_identity() {
    let source_id = AssetId::new();
    let texture_id = AssetId::new();
    let texture = "project://assets/textures/sheet.png".to_owned();
    let sprite = format!("{texture}#sprite/idle.sprite");
    let request = analyze_request(source_id, "/project/assets/source.bin", Some((texture, texture_id)));
    let sprite_id = AssetId::subasset(texture_id, "sprite/idle.sprite");
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_resolved_asset_references(&request, [sprite.clone()])
        .unwrap();

    analysis.validate_for(&request).unwrap();
    assert_eq!(analysis.asset_dependencies(), &[sprite_id]);
    assert_eq!(analysis.resolved_asset_references().get(&sprite), Some(&sprite_id));
}

#[test]
fn execute_request_resolves_only_identity_declared_references() {
    let source_id = AssetId::new();
    let dependency = AssetId::new();
    let undeclared = AssetId::new();
    let reference = "project://assets/dependency.bin".to_owned();
    let identity = action_identity(
        source_id,
        vec![
            ImportAssetDependency::new(
                dependency,
                Some(crate::hash_bytes(b"dependency")),
                vec![reference.clone()],
            )
            .unwrap(),
        ],
    );
    let execute =
        ImportExecuteRequest::new(identity, "/project/assets/source.bin", "/tmp/output", "/project/assets").unwrap();

    assert_eq!(execute.resolve_asset_reference(&reference), Some(dependency));
    assert_eq!(execute.resolve_asset_reference(&undeclared.to_string()), None);
    assert_eq!(execute.asset_dependencies()[0].asset_id(), dependency);
}

#[test]
fn execute_request_derives_subasset_id_from_primary_identity() {
    let source_id = AssetId::new();
    let request = execute_request(source_id, "/project/assets/source.bin");

    assert_eq!(
        request.subasset_id("material/0.acaciadata").unwrap(),
        AssetId::subasset(source_id, "material/0.acaciadata")
    );
}

#[test]
fn action_roundtrip_preserves_execute_request() {
    let request = ImporterRequest::Execute(execute_request(AssetId::new(), "/project/assets/source.bin"));
    let encoded = serde_json::to_vec(&request).unwrap();
    let decoded: ImporterRequest = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(decoded, request);
}

#[test]
fn analysis_canonicalizes_declared_inputs_and_dependencies() {
    let first_dependency = AssetId::new();
    let second_dependency = AssetId::new();
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_source_inputs(vec![
            PathBuf::from("z"),
            PathBuf::from("primary"),
            PathBuf::from("secondary"),
            PathBuf::from("a"),
        ])
        .unwrap()
        .with_claimed_sources(vec![PathBuf::from("secondary"), PathBuf::from("primary")])
        .unwrap()
        .with_asset_dependencies(vec![second_dependency, first_dependency])
        .unwrap();

    assert_eq!(
        analysis.source_inputs(),
        &[
            PathBuf::from("a"),
            PathBuf::from("primary"),
            PathBuf::from("secondary"),
            PathBuf::from("z"),
        ]
    );
    assert_eq!(
        analysis.claimed_sources(),
        &[PathBuf::from("primary"), PathBuf::from("secondary")]
    );
    assert!(
        analysis
            .asset_dependencies()
            .windows(2)
            .all(|pair| pair[0].value() < pair[1].value())
    );
}

#[test]
fn strict_import_input_paths_reject_source_outside_asset_root() {
    let source_id = AssetId::new();
    let source_key = AssetKey::project("assets/source.bin").unwrap();
    for source_path in ["/elsewhere/source.bin", "/project/assets/../source.bin"] {
        let error = ImportAnalyzeRequest::new(
            source_id,
            source_key.clone(),
            source_path,
            "/project",
            ImporterSettings::empty(),
            ImportTarget::default(),
            BTreeMap::from([(source_key.clone(), source_id)]),
        )
        .unwrap_err();
        assert!(matches!(error, ImportAnalyzeRequestError::InvalidSourcePath { .. }));
    }
}

#[test]
fn strict_import_input_paths_reject_declared_inputs_outside_asset_root() {
    let source_id = AssetId::new();
    let request = analyze_request(source_id, "/project/assets/source.bin", None);
    for input in [
        PathBuf::from("/outside/input.bin"),
        PathBuf::from("/project/assets/../input.bin"),
    ] {
        let analysis = ImportAnalysis::new("algorithm")
            .unwrap()
            .with_source_inputs(vec![input])
            .unwrap();
        assert!(matches!(
            analysis.validate_for(&request),
            Err(ImportAnalysisError::InvalidFilesystemInput { .. })
        ));
    }
}

#[test]
fn analysis_rejects_claims_missing_from_complete_source_inputs() {
    let result = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_claimed_sources(vec![PathBuf::from("secondary")]);
    assert!(matches!(
        result,
        Err(ImportAnalysisError::ClaimedSourceNotDeclared { .. })
    ));
}

#[test]
fn strict_import_input_paths_validate_deserialized_execute_requests() {
    let execute = execute_request(AssetId::new(), "/project/assets/source.bin");
    let mut outside_source = serde_json::to_value(&execute).unwrap();
    outside_source["source_path"] = serde_json::json!("/outside/source.bin");

    assert!(serde_json::from_value::<ImportExecuteRequest>(outside_source).is_err());
}

#[cfg(unix)]
#[test]
fn strict_import_input_paths_resolve_aliases_and_reject_symlink_escapes() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let real_root = temp.path().join("assets");
    let alias_root = temp.path().join("asset-alias");
    std::fs::create_dir(&real_root).unwrap();
    symlink(&real_root, &alias_root).unwrap();
    let source = alias_root.join("source.bin");
    let dependency = real_root.join("dependency.bin");
    std::fs::write(&source, b"source").unwrap();
    std::fs::write(&dependency, b"dependency").unwrap();

    let source_id = AssetId::new();
    let source_key = AssetKey::project("assets/source.bin").unwrap();
    let request = ImportAnalyzeRequest::new(
        source_id,
        source_key.clone(),
        source.to_string_lossy(),
        alias_root.to_string_lossy(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(source_key.clone(), source_id)]),
    )
    .unwrap();
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_source_inputs(vec![std::fs::canonicalize(&dependency).unwrap()])
        .unwrap();
    analysis.validate_for(&request).unwrap();
    ImportExecuteRequest::new(
        action_identity(source_id, Vec::new()),
        source.to_string_lossy(),
        "/tmp/output",
        alias_root.to_string_lossy(),
    )
    .unwrap();

    let outside = temp.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("escaped.bin"), b"escaped").unwrap();
    symlink(&outside, real_root.join("escape")).unwrap();
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_source_inputs(vec![real_root.join("escape/escaped.bin")])
        .unwrap();
    assert!(matches!(
        analysis.validate_for(&request),
        Err(ImportAnalysisError::InvalidFilesystemInput { .. })
    ));
}

#[test]
fn execute_result_accepts_declared_external_and_action_local_dependencies() {
    let source_id = AssetId::new();
    let external = AssetId::new();
    let execute = ImportExecuteRequest::new(
        action_identity(
            source_id,
            vec![ImportAssetDependency::new(external, None, Vec::new()).unwrap()],
        ),
        "/project/assets/source.bin",
        "/tmp/output",
        "/project/assets",
    )
    .unwrap();
    let child = execute.subasset_id("child.bin").unwrap();
    let result = ImportResult {
        outputs: vec![
            ImportOutput {
                asset_id: source_id,
                subasset: None,
                type_name: "Source".to_owned(),
                output_path: "/tmp/output/source".to_owned(),
                dependencies: vec![external],
                references: Vec::new(),
            },
            ImportOutput {
                asset_id: child,
                subasset: Some("child.bin".to_owned()),
                type_name: "Child".to_owned(),
                output_path: "/tmp/output/child".to_owned(),
                dependencies: vec![source_id],
                references: Vec::new(),
            },
        ],
    };

    execute.validate_result(&result).unwrap();
}

#[test]
fn execute_result_rejects_self_output_dependency() {
    let source_id = AssetId::new();
    let execute = ImportExecuteRequest::new(
        action_identity(source_id, Vec::new()),
        "/project/assets/source.bin",
        "/tmp/output",
        "/project/assets",
    )
    .unwrap();
    let result = ImportResult::single(source_id, "Source", "/tmp/output/source", vec![source_id]);

    assert!(matches!(
        execute.validate_result(&result),
        Err(ImportExecuteRequestError::SelfOutputDependency { output_asset_id })
            if output_asset_id == source_id
    ));
}

#[test]
fn action_rejects_unknown_fields() {
    let encoded = br#"{
        "action":"validate_settings",
        "request":{"settings":{},"unexpected":true}
    }"#;
    assert!(serde_json::from_slice::<ImporterRequest>(encoded).is_err());
}

#[test]
fn execute_request_exposes_the_identity_source_inputs() {
    let source_id = AssetId::new();
    let palette = AssetKey::project("assets/palette.bin").unwrap();
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(source_id, source_key(), crate::hash_bytes(b"source")).unwrap(),
        vec![ImportSourceInput::new(palette.clone(), Some(crate::hash_bytes(b"palette")), true).unwrap()],
        Vec::new(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        ImporterActionIdentity::new(
            "test",
            "algorithm",
            "default",
            "acacia-asset",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();

    let execute =
        ImportExecuteRequest::new(identity, "/project/assets/source.bin", "/tmp/output", "/project/assets").unwrap();

    assert_eq!(execute.source_inputs(), execute.identity().source_inputs());
    let [input] = execute.source_inputs() else {
        panic!("one source input, got {:?}", execute.source_inputs());
    };
    assert_eq!(input.source_key(), &palette);
    assert!(input.is_claimed());
}

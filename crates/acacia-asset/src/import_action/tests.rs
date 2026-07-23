use super::*;

fn analyze_request(
    source_id: AssetId,
    source_path: &str,
    reference: Option<(String, AssetId)>,
) -> ImportAnalyzeRequest {
    let source_key = AssetKey::project("assets/source.bin").unwrap();
    let mut asset_ids_by_key = BTreeMap::from([(source_key.clone(), source_id)]);
    if let Some((key, asset_id)) = &reference {
        asset_ids_by_key.insert(AssetKey::parse(key).unwrap(), *asset_id);
    }
    ImportAnalyzeRequest::new(
        source_id,
        source_key,
        source_path,
        "/project",
        ImporterSettings::empty(),
        ImportTarget::default(),
        asset_ids_by_key,
    )
    .unwrap()
}

fn execute_request(source_id: AssetId, source_path: &str) -> ImportExecuteRequest {
    let request = analyze_request(source_id, source_path, None);
    let analysis = ImportAnalysis::new("algorithm").unwrap();
    ImportExecuteRequest::from_analysis(&request, &analysis, "/tmp/output").unwrap()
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
    assert_eq!(request.asset_root(), "/project");
    assert_eq!(
        request.resolve_asset_reference(&reference),
        Some(dependency)
    );
}

#[test]
fn analyze_request_resolves_subassets_from_their_canonical_source_identity() {
    let source_id = AssetId::new();
    let texture_id = AssetId::new();
    let texture = "project://assets/textures/sheet.png".to_owned();
    let sprite = format!("{texture}#sprite/idle.sprite");
    let request = analyze_request(
        source_id,
        "/project/assets/source.bin",
        Some((texture, texture_id)),
    );
    let sprite_id = AssetId::subasset(texture_id, "sprite/idle.sprite");
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_resolved_asset_references(&request, [sprite.clone()])
        .unwrap();

    analysis.validate_for(&request).unwrap();
    let execute = ImportExecuteRequest::from_analysis(&request, &analysis, "/tmp/output").unwrap();
    assert_eq!(execute.resolve_asset_reference(&sprite), Some(sprite_id));
    assert_eq!(execute.dependencies(), &[sprite_id]);
}

#[test]
fn execute_request_contains_only_analysis_declared_references() {
    let source_id = AssetId::new();
    let dependency = AssetId::new();
    let undeclared = AssetId::new();
    let reference = "project://assets/dependency.bin".to_owned();
    let request = analyze_request(
        source_id,
        "/project/assets/source.bin",
        Some((reference.clone(), dependency)),
    );
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_external_asset_dependencies(vec![dependency])
        .unwrap()
        .with_resolved_asset_references(&request, [reference.clone()])
        .unwrap();
    let execute = ImportExecuteRequest::from_analysis(&request, &analysis, "/tmp/output").unwrap();

    assert_eq!(
        execute.resolve_asset_reference(&reference),
        Some(dependency)
    );
    assert_eq!(
        execute.resolve_asset_reference(&undeclared.to_string()),
        None
    );
    assert_eq!(execute.dependencies(), &[dependency]);
}

#[test]
fn execute_request_derives_subasset_id_from_source_identity_and_canonical_fragment() {
    let source_id = AssetId::new();
    let request = execute_request(source_id, "/project/assets/source.bin");

    assert_eq!(
        request.subasset_id("material/0.acaciadata").unwrap(),
        AssetId::subasset(source_id, "material/0.acaciadata")
    );
}

#[test]
fn action_roundtrip_preserves_execute_request() {
    let request = ImporterRequest::Execute(execute_request(
        AssetId::new(),
        "/project/assets/source.bin",
    ));
    let encoded = serde_json::to_vec(&request).unwrap();
    let decoded: ImporterRequest = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(decoded, request);
}

#[test]
fn strict_import_input_paths_canonicalize_all_declared_inputs() {
    let first_dependency = AssetId::new();
    let second_dependency = AssetId::new();
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_fingerprint_inputs(vec![PathBuf::from("z"), PathBuf::from("a")])
        .unwrap()
        .with_claimed_sources(vec![PathBuf::from("secondary"), PathBuf::from("primary")])
        .unwrap()
        .with_external_asset_dependencies(vec![second_dependency, first_dependency])
        .unwrap();

    assert_eq!(
        analysis.fingerprint_inputs(),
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
    assert!(analysis
        .external_asset_dependencies()
        .windows(2)
        .all(|pair| pair[0].uuid() < pair[1].uuid()));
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
        assert!(matches!(
            error,
            ImportAnalyzeRequestError::InvalidSourcePath { .. }
        ));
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
            .with_fingerprint_inputs(vec![input])
            .unwrap();
        assert!(matches!(
            analysis.validate_for(&request),
            Err(ImportAnalysisError::InvalidFilesystemInput { .. })
        ));
    }
}

#[test]
fn strict_import_input_paths_include_claimed_sources_in_fingerprint() {
    let claimed = PathBuf::from("/project/assets/source.bin.meta");
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_claimed_sources(vec![claimed.clone()])
        .unwrap();

    assert_eq!(analysis.claimed_sources(), std::slice::from_ref(&claimed));
    assert_eq!(
        analysis.fingerprint_inputs(),
        std::slice::from_ref(&claimed)
    );
}

#[test]
fn strict_import_input_paths_validate_deserialized_execute_requests() {
    let source_id = AssetId::new();
    let request = analyze_request(source_id, "/project/assets/source.bin", None);
    let claimed = PathBuf::from("/project/assets/source.bin.meta");
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_claimed_sources(vec![claimed])
        .unwrap();
    let execute = ImportExecuteRequest::from_analysis(&request, &analysis, "/tmp/output").unwrap();

    let mut outside_source = serde_json::to_value(&execute).unwrap();
    outside_source["source_path"] = serde_json::json!("/outside/source.bin");
    assert!(serde_json::from_value::<ImportExecuteRequest>(outside_source).is_err());

    let mut outside_input = serde_json::to_value(&execute).unwrap();
    outside_input["fingerprint_inputs"][0] = serde_json::json!("/outside/source.bin.meta");
    assert!(serde_json::from_value::<ImportExecuteRequest>(outside_input).is_err());

    let mut missing_fingerprint = serde_json::to_value(&execute).unwrap();
    missing_fingerprint["fingerprint_inputs"] = serde_json::json!([]);
    assert!(serde_json::from_value::<ImportExecuteRequest>(missing_fingerprint).is_err());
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
        .with_fingerprint_inputs(vec![std::fs::canonicalize(&dependency).unwrap()])
        .unwrap();
    analysis.validate_for(&request).unwrap();

    let outside = temp.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("escaped.bin"), b"escaped").unwrap();
    symlink(&outside, real_root.join("escape")).unwrap();
    let request = ImportAnalyzeRequest::new(
        source_id,
        source_key.clone(),
        real_root.join("source.bin").to_string_lossy(),
        real_root.to_string_lossy(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(source_key, source_id)]),
    )
    .unwrap();
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_fingerprint_inputs(vec![real_root.join("escape/escaped.bin")])
        .unwrap();
    assert!(matches!(
        analysis.validate_for(&request),
        Err(ImportAnalysisError::InvalidFilesystemInput { .. })
    ));
}

#[test]
fn analysis_validates_resolved_references_against_the_analyze_map() {
    let source_id = AssetId::new();
    let dependency = AssetId::new();
    let reference = "project://assets/dependency.bin".to_owned();
    let request = analyze_request(
        source_id,
        "/project/assets/source.bin",
        Some((reference.clone(), dependency)),
    );
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_external_asset_dependencies(vec![dependency])
        .unwrap()
        .with_resolved_asset_references(&request, [reference])
        .unwrap();

    analysis.validate_for(&request).unwrap();
}

#[test]
fn execute_result_accepts_declared_external_and_action_local_dependencies() {
    let source_id = AssetId::new();
    let external = AssetId::new();
    let reference = "project://assets/dependency.bin".to_owned();
    let request = analyze_request(
        source_id,
        "/project/assets/source.bin",
        Some((reference.clone(), external)),
    );
    let analysis = ImportAnalysis::new("algorithm")
        .unwrap()
        .with_external_asset_dependencies(vec![external])
        .unwrap()
        .with_resolved_asset_references(&request, [reference])
        .unwrap();
    let execute = ImportExecuteRequest::from_analysis(&request, &analysis, "/tmp/output").unwrap();
    let child = execute.subasset_id("child.bin").unwrap();
    let result = ImportResult {
        outputs: vec![
            ImportOutput {
                asset_id: source_id,
                subasset: None,
                type_name: "Source".to_owned(),
                output_path: "/tmp/output/source".to_owned(),
                dependencies: vec![external],
            },
            ImportOutput {
                asset_id: child,
                subasset: Some("child.bin".to_owned()),
                type_name: "Child".to_owned(),
                output_path: "/tmp/output/child".to_owned(),
                dependencies: vec![source_id],
            },
        ],
    };

    execute.validate_result(&result).unwrap();
}

#[test]
fn action_rejects_unknown_fields() {
    let encoded = br#"{
        "action":"validate_settings",
        "request":{"settings":{},"unexpected":true}
    }"#;
    assert!(serde_json::from_slice::<ImporterRequest>(encoded).is_err());
}

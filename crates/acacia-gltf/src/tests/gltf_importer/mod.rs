use super::*;
use std::fs;

#[test]
fn importer_algorithm_identity_tracks_shared_writer() {
    assert_eq!(
        [
            GLTF_IMPORTER_STATIC_ALGORITHM,
            GLTF_IMPORTER_ANIMATED_ALGORITHM,
        ],
        [
            "typed-payload-static-emit13",
            "typed-payload-acaciadata-animation-emit13",
        ],
        "changing the shared model-import writer REQUIRES bumping MODEL_IMPORT_ALGORITHM because \
         the constant is the import cache's invalidation key"
    );
}

fn analyze_request(source: &Path, asset_root: &Path) -> ImportAnalyzeRequest {
    let source = source.canonicalize().unwrap();
    let asset_root = asset_root.canonicalize().unwrap();
    let asset_id = acacia_core::AssetId::new();
    let source_key = acacia_asset::AssetKey::project("assets/test.gltf").unwrap();
    ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy(),
        asset_root.to_string_lossy(),
        acacia_model_import::model_import_settings_schema(model_import_capabilities(true))
            .defaults(),
        acacia_asset::ImportTarget::default(),
        [(source_key, asset_id)].into_iter().collect(),
    )
    .unwrap()
}

#[test]
fn extensions_are_ordered_gltf_then_glb() {
    assert_eq!(GltfImporter.metadata().extensions, &["gltf", "glb"]);
}

/// A `.gltf` naming an external `.bin` buffer and an external image reports
/// both as filesystem inputs, while a data-URI image contributes no external
/// file (its bytes live in the source and are covered by the source hash).
#[test]
fn model_input_files_lists_external_buffer_and_image_not_data_uri() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gltf = dir.path().join("scene.gltf");
    fs::create_dir(dir.path().join("textures")).expect("create textures");
    fs::write(dir.path().join("geometry.bin"), [0, 0, 0, 0]).expect("write buffer");
    fs::write(dir.path().join("textures/color.png"), [1, 2, 3]).expect("write image");
    let json = r#"{
        "asset": {"version": "2.0"},
        "buffers": [{"uri": "geometry.bin", "byteLength": 4}],
        "images": [
            {"uri": "textures/color.png"},
            {"uri": "data:image/png;base64,AQID"}
        ]
    }"#;
    fs::write(&gltf, json).expect("write gltf");

    let asset_root = dir.path().canonicalize().unwrap();
    let inputs = model_input_files(&gltf, &asset_root).unwrap();
    assert!(
        inputs.contains(&fs::canonicalize(dir.path().join("geometry.bin")).unwrap()),
        "external buffer must be listed: {inputs:?}"
    );
    assert!(
        inputs.contains(&fs::canonicalize(dir.path().join("textures/color.png")).unwrap()),
        "external image must be listed: {inputs:?}"
    );
    assert!(
        !inputs.iter().any(|p| p.to_string_lossy().contains("data:")),
        "data-URI image must not be listed as a file: {inputs:?}"
    );
}

#[test]
fn analysis_does_not_decode_embedded_data_uris() {
    let dir = tempfile::tempdir().expect("tempdir");
    let asset_root = dir.path().canonicalize().unwrap();
    let gltf = asset_root.join("scene.gltf");
    fs::write(
        &gltf,
        r#"{
            "asset":{"version":"2.0"},
            "buffers":[
                {"uri":"data:application/octet-stream;base64,not-valid-base64","byteLength":4}
            ]
        }"#,
    )
    .expect("write gltf");

    let analysis = GltfImporter
        .analyze(&analyze_request(&gltf, &asset_root))
        .expect("embedded bytes are not external analysis inputs");
    assert!(analysis.source_inputs().is_empty());
}

#[test]
fn analysis_rejects_missing_external_inputs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gltf = dir.path().join("scene.gltf");
    fs::write(
        &gltf,
        r#"{"asset": {"version": "2.0"}, "buffers": [{"uri": "missing.bin", "byteLength": 4}]}"#,
    )
    .expect("write gltf");

    let error = GltfImporter
        .analyze(&analyze_request(&gltf, dir.path()))
        .unwrap_err();
    assert!(error.to_string().contains("missing.bin"));
}

#[test]
fn analysis_rejects_unsupported_uri_schemes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gltf = dir.path().join("scene.gltf");
    fs::write(
        &gltf,
        r#"{"asset": {"version": "2.0"}, "buffers": [{"uri": "https://example.com/data.bin", "byteLength": 4}]}"#,
    )
    .expect("write gltf");

    let error = GltfImporter
        .analyze(&analyze_request(&gltf, dir.path()))
        .unwrap_err();
    assert!(error.to_string().contains("unsupported"));
}

#[test]
fn analysis_rejects_external_inputs_outside_asset_root_before_loading() {
    let project = tempfile::tempdir().expect("tempdir");
    let project_root = project.path().canonicalize().unwrap();
    let asset_root = project_root.join("assets");
    fs::create_dir(&asset_root).expect("create assets");
    let outside = project_root.join("outside.bin");
    fs::write(&outside, [1, 2, 3, 4]).expect("write outside buffer");
    let gltf = asset_root.join("scene.gltf");
    fs::write(
        &gltf,
        r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"../outside.bin","byteLength":4}]}"#,
    )
    .expect("write gltf");

    let error = GltfImporter
        .analyze(&analyze_request(&gltf, &asset_root))
        .expect_err("outside-root buffer must be rejected");
    assert!(error.to_string().contains("outside model asset root"));
}

#[test]
fn analysis_rejects_nonregular_external_inputs_before_loading() {
    let project = tempfile::tempdir().expect("tempdir");
    let asset_root = project.path().canonicalize().unwrap();
    let directory = asset_root.join("buffer.bin");
    fs::create_dir(&directory).expect("create nonregular buffer");
    let gltf = asset_root.join("scene.gltf");
    fs::write(
        &gltf,
        r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"buffer.bin","byteLength":4}]}"#,
    )
    .expect("write gltf");

    let error = GltfImporter
        .analyze(&analyze_request(&gltf, &asset_root))
        .expect_err("nonregular buffer must be rejected");
    assert!(error.to_string().contains("must be a regular file"));
}

fn settings_with_texture_reference(reference: &str) -> acacia_asset::ImporterSettings {
    let mut values =
        acacia_model_import::model_import_settings_schema(model_import_capabilities(true))
            .defaults()
            .values()
            .clone();
    values.insert(
        "textures".to_owned(),
        acacia_asset::ImporterSettingValue::Table(
            [(
                "albedo.png".to_owned(),
                acacia_asset::ImporterSettingValue::String(reference.to_owned()),
            )]
            .into_iter()
            .collect(),
        ),
    );
    acacia_asset::ImporterSettings::new(values).unwrap()
}

#[test]
fn analysis_declares_model_registry_texture_references() {
    let source_dir = tempfile::tempdir().unwrap();
    let asset_root = source_dir.path().canonicalize().unwrap();
    let source = asset_root.join("model.gltf");
    fs::write(&source, r#"{"asset":{"version":"2.0"}}"#).unwrap();
    let source_id = acacia_core::AssetId::new();
    let texture_id = acacia_core::AssetId::new();
    let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
    let texture_key = acacia_asset::AssetKey::project("assets/albedo.png").unwrap();
    let reference = texture_key.as_str().to_owned();
    let request = ImportAnalyzeRequest::new(
        source_id,
        source_key.clone(),
        source.to_string_lossy(),
        asset_root.to_string_lossy(),
        settings_with_texture_reference(&reference),
        acacia_asset::ImportTarget::default(),
        [(source_key, source_id), (texture_key, texture_id)]
            .into_iter()
            .collect(),
    )
    .unwrap();

    let analysis = GltfImporter.analyze(&request).unwrap();
    analysis.validate_for(&request).unwrap();
    assert_eq!(
        analysis.resolved_asset_references().get(&reference),
        Some(&texture_id)
    );
    assert_eq!(analysis.asset_dependencies(), &[texture_id]);

    let execute = acacia_import_test_support::test_execute_request(
        &GltfImporter,
        &request,
        &analysis,
        Path::new("/tmp"),
    );
    assert_eq!(
        execute.resolve_asset_reference(&reference),
        Some(texture_id)
    );
    assert_eq!(
        execute.resolve_asset_reference("project://assets/undeclared.png"),
        None
    );
}

#[test]
fn analysis_rejects_unknown_model_registry_texture_references() {
    let source_dir = tempfile::tempdir().unwrap();
    let asset_root = source_dir.path().canonicalize().unwrap();
    let source = asset_root.join("model.gltf");
    fs::write(&source, r#"{"asset":{"version":"2.0"}}"#).unwrap();
    let source_id = acacia_core::AssetId::new();
    let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
    let reference = "project://assets/missing.png";
    let request = ImportAnalyzeRequest::new(
        source_id,
        source_key.clone(),
        source.to_string_lossy(),
        asset_root.to_string_lossy(),
        settings_with_texture_reference(reference),
        acacia_asset::ImportTarget::default(),
        [(source_key, source_id)].into_iter().collect(),
    )
    .unwrap();

    let error = GltfImporter.analyze(&request).unwrap_err();
    assert!(error.to_string().contains(reference));
}

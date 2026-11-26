use super::*;
use std::collections::{BTreeMap, HashSet};

const PROFILE_TYPE: &str = "acacia.terrain.shapeprofile";

fn analyze_request(
    source: &Path,
    asset_root: &Path,
    known_assets: &[(&str, AssetId)],
) -> ImportAnalyzeRequest {
    let profile_id = AssetId::new();
    let profile_key = acacia_asset::AssetKey::project("assets/profile.acaciadata").unwrap();
    let mut registry = BTreeMap::from([(profile_key.clone(), profile_id)]);
    for &(path, id) in known_assets {
        registry.insert(acacia_asset::AssetKey::project(path).unwrap(), id);
    }
    ImportAnalyzeRequest::new(
        profile_id,
        profile_key,
        source.to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        registry,
    )
    .unwrap()
}

fn execute_analysis(
    importer: &AcaciaDataImporter,
    request: &ImportAnalyzeRequest,
    analysis: &ImportAnalysis,
) -> ImportResult {
    let primary = acacia_asset::ImportPrimaryInput::new(
        request.asset_id(),
        request.source_key().clone(),
        acacia_asset::hash_file(Path::new(request.source_path())).unwrap(),
    )
    .unwrap();
    let dependencies = analysis
        .asset_dependencies()
        .iter()
        .map(|id| {
            let references = analysis
                .resolved_asset_references()
                .iter()
                .filter(|(_, resolved)| *resolved == id)
                .map(|(reference, _)| reference.clone())
                .collect();
            acacia_asset::ImportAssetDependency::new(*id, None, references).unwrap()
        })
        .collect();
    let identity = acacia_asset::ImportActionIdentity::new(
        primary,
        Vec::new(),
        dependencies,
        request.settings().clone(),
        request.target().clone(),
        acacia_asset::ImporterActionIdentity::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            analysis.action_variant().to_string(),
            "acacia-import",
            "test-engine",
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    let execute = ImportExecuteRequest::new(
        identity,
        request.source_path().to_string(),
        Path::new(request.asset_root())
            .join("cache")
            .to_string_lossy()
            .into_owned(),
        request.asset_root().to_string(),
    )
    .unwrap();
    importer.execute(&execute, &mut ()).unwrap()
}

#[test]
fn profile_source_bakes_with_sprite_and_texture_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let asset_root = dir.path().canonicalize().unwrap();
    let source = asset_root.join("profile.acaciadata");
    let known_assets = [
        ("assets/fill.png", AssetId::new()),
        ("assets/fill-normal.png", AssetId::new()),
        ("assets/ground.sprite", AssetId::new()),
        ("assets/ground-alternate.sprite", AssetId::new()),
        ("assets/wall.sprite", AssetId::new()),
        ("assets/corner.sprite", AssetId::new()),
    ];
    let [fill, normal, ground, alternate, wall, corner] = known_assets.map(|(_, id)| id);
    let text = format!(
        r#"type = "{PROFILE_TYPE}"

[fill]
texture = "{fill}"
normal_map = "{normal}"
offset = 0.25

[[angle_ranges]]
start = -45.0
end = 45.0
order = 0
sprites = ["{ground}", "{alternate}"]

[[angle_ranges]]
start = 45.0
end = 135.0
order = 1
sprites = ["{wall}"]

[[corners]]
kind = "outer_top_left"
sprite = "{corner}"
"#
    );
    fs::write(&source, &text).unwrap();
    let request = analyze_request(&source, &asset_root, &known_assets);
    let importer = AcaciaDataImporter::test_default();
    let analysis = importer.analyze(&request).unwrap();
    let expected: HashSet<_> = known_assets.iter().map(|(_, id)| *id).collect();

    assert_eq!(
        analysis
            .asset_dependencies()
            .iter()
            .copied()
            .collect::<HashSet<_>>(),
        expected
    );
    assert_eq!(analysis.asset_dependencies().len(), expected.len());
    for (_, id) in known_assets {
        assert_eq!(
            analysis.resolved_asset_references().get(&id.to_string()),
            Some(&id)
        );
    }

    let result = execute_analysis(&importer, &request, &analysis);
    assert_eq!(result.outputs.len(), 1);
    let output = &result.outputs[0];
    assert_eq!(output.type_name, PROFILE_TYPE);
    assert_eq!(
        output.dependencies.iter().copied().collect::<HashSet<_>>(),
        expected
    );
    assert_eq!(output.dependencies.len(), expected.len());
    let bytes = fs::read(&output.output_path).unwrap();
    let payload = acacia_binary::binary_value::decode(&bytes).unwrap();
    let authored: acacia_binary::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        payload, authored,
        "the baked payload must retain every source UUID"
    );
}

#[test]
fn empty_shape_profile_has_no_import_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let asset_root = dir.path().canonicalize().unwrap();
    let source = asset_root.join("profile.acaciadata");
    let text = format!("type = \"{PROFILE_TYPE}\"\n");
    fs::write(&source, &text).unwrap();
    let request = analyze_request(&source, &asset_root, &[]);
    let importer = AcaciaDataImporter::test_default();
    let analysis = importer.analyze(&request).unwrap();
    assert!(analysis.asset_dependencies().is_empty());
    assert!(analysis.resolved_asset_references().is_empty());

    let result = execute_analysis(&importer, &request, &analysis);
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, PROFILE_TYPE);
    assert!(result.outputs[0].dependencies.is_empty());
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let expected: acacia_binary::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        acacia_binary::binary_value::decode(&bytes).unwrap(),
        expected
    );
}

#[test]
fn shape_profile_import_rejects_unknown_texture_and_sprite_references() {
    let dir = tempfile::tempdir().unwrap();
    let asset_root = dir.path().canonicalize().unwrap();
    let source = asset_root.join("profile.acaciadata");
    let unknown = AssetId::new();
    let cases = [
        format!("[fill]\ntexture = \"{unknown}\"\n"),
        format!("[fill]\nnormal_map = \"{unknown}\"\n"),
        format!("[[angle_ranges]]\nstart = -45.0\nend = 45.0\nsprites = [\"{unknown}\"]\n"),
        format!("[[corners]]\nkind = \"outer_top_left\"\nsprite = \"{unknown}\"\n"),
    ];
    let importer = AcaciaDataImporter::test_default();
    for fields in cases {
        fs::write(&source, format!("type = \"{PROFILE_TYPE}\"\n{fields}")).unwrap();
        let request = analyze_request(&source, &asset_root, &[]);
        let error = importer
            .analyze(&request)
            .expect_err("unknown asset must fail analysis");
        assert!(error.to_string().contains(&unknown.to_string()), "{error}");
    }
}

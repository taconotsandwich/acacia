use std::collections::{BTreeMap, HashSet};

use super::*;

#[test]
fn tileset3d_source_bakes_with_mesh_and_material_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let asset_root = dir.path().canonicalize().unwrap();
    let source = asset_root.join("blocks.acaciadata");
    let tileset_id = AssetId::new();
    let mesh_id = AssetId::new();
    let ramp_id = AssetId::new();
    let material_id = AssetId::new();
    let preview_id = AssetId::new();
    let mesh_reference = "project://assets/meshes/floor.mesh";
    let ramp_reference = "project://assets/meshes/ramp.mesh";
    let preview_reference = "project://assets/textures/ramp.png";
    let material_reference = material_id.to_string();
    fs::write(
        &source,
        format!(
            "type = \"{TILESET_3D_TYPE_NAME}\"\n\
             \n[[tiles]]\nid = 0\nname = \"Floor\"\npreview = \"{}\"\n\
             \n[[tiles.parts]]\nmesh = \"{mesh_reference}\"\nmaterial = \"{material_reference}\"\n\
             \n[[tiles]]\nid = 1\nname = \"Ramp\"\npreview = \"{preview_reference}\"\n\
             collision = \"mesh\"\ncollision_mesh = \"{ramp_reference}\"\n\
             \n[[tiles.parts]]\nmesh = \"{ramp_reference}\"\nmaterial = \"{material_reference}\"\n\
             rotation = [0.0, 0.0, 0.0, 1.0]\n",
            AssetId::NIL,
        ),
    )
    .unwrap();

    let tileset_key = acacia_asset::AssetKey::project("assets/blocks.acaciadata").unwrap();
    let mut known = BTreeMap::from([(tileset_key.clone(), tileset_id)]);
    for (reference, id) in [
        (mesh_reference, mesh_id),
        (ramp_reference, ramp_id),
        (preview_reference, preview_id),
        ("project://assets/materials/stone.acaciadata", material_id),
    ] {
        known.insert(acacia_asset::AssetKey::parse(reference).unwrap(), id);
    }
    let analyze = ImportAnalyzeRequest::new(
        tileset_id,
        tileset_key.clone(),
        source.to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        known,
    )
    .unwrap();
    let importer = AcaciaDataImporter::test_default();
    let analysis = importer.analyze(&analyze).unwrap();

    let expected = HashSet::from([mesh_id, ramp_id, material_id, preview_id]);
    assert_eq!(analysis.asset_dependencies().len(), expected.len());
    assert_eq!(
        analysis.asset_dependencies().iter().copied().collect::<HashSet<_>>(),
        expected
    );
    assert!(analysis.action_variant().contains(TILESET_3D_ACTION));

    let primary =
        acacia_asset::ImportPrimaryInput::new(tileset_id, tileset_key, acacia_asset::hash_file(&source).unwrap())
            .unwrap();
    let dependencies = [
        (mesh_id, mesh_reference.to_string()),
        (ramp_id, ramp_reference.to_string()),
        (preview_id, preview_reference.to_string()),
        (material_id, material_reference.clone()),
    ]
    .into_iter()
    .map(|(id, reference)| acacia_asset::ImportAssetDependency::new(id, None, vec![reference]).unwrap())
    .collect();
    let identity = acacia_asset::ImportActionIdentity::new(
        primary,
        Vec::new(),
        dependencies,
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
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
        source.to_string_lossy().into_owned(),
        asset_root.join("cache").to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
    )
    .unwrap();
    let result = importer.execute(&execute, &mut ()).unwrap();

    assert_eq!(result.outputs[0].type_name, TILESET_3D_TYPE_NAME);
    assert_eq!(
        result.outputs[0].dependencies.iter().copied().collect::<HashSet<_>>(),
        expected
    );
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let value = acacia_binary::binary_value::decode(&bytes).unwrap();
    let text = |value: &acacia_binary::Value, field: &str| {
        value
            .get(field)
            .and_then(acacia_binary::Value::as_str)
            .map(str::to_string)
    };
    let floor = &value["tiles"][0];
    let ramp = &value["tiles"][1];
    assert_eq!(text(floor, "preview"), Some(AssetId::NIL.to_string()));
    assert_eq!(text(&floor["parts"][0], "mesh"), Some(mesh_id.to_string()));
    assert_eq!(text(&floor["parts"][0], "material"), Some(material_reference));
    assert_eq!(text(ramp, "preview"), Some(preview_id.to_string()));
    assert_eq!(text(ramp, "collision_mesh"), Some(ramp_id.to_string()));
    assert_eq!(text(&ramp["parts"][0], "mesh"), Some(ramp_id.to_string()));
}

#[test]
fn tileset3d_source_rejects_a_part_without_a_mesh() {
    let dir = tempfile::tempdir().unwrap();
    let asset_root = dir.path().canonicalize().unwrap();
    let source = asset_root.join("blocks.acaciadata");
    let tileset_id = AssetId::new();
    fs::write(
        &source,
        format!(
            "type = \"{TILESET_3D_TYPE_NAME}\"\n[[tiles]]\nid = 0\n[[tiles.parts]]\nmaterial = \"{}\"\n",
            AssetId::NIL,
        ),
    )
    .unwrap();
    let tileset_key = acacia_asset::AssetKey::project("assets/blocks.acaciadata").unwrap();
    let analyze = ImportAnalyzeRequest::new(
        tileset_id,
        tileset_key.clone(),
        source.to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        BTreeMap::from([(tileset_key, tileset_id)]),
    )
    .unwrap();
    let error = AcaciaDataImporter::test_default().analyze(&analyze).unwrap_err();
    assert_eq!(error.import_field(), Some("tiles[0].parts[0].mesh"), "{error}");
    assert!(error.to_string().contains("nonempty asset reference"), "{error}");
}

/// The analysis of a tileset source with `body` after its type header, in a
/// project that knows the assets of `known`.
fn analyze_tileset3d(
    body: &str,
    known: &[(&str, AssetId)],
) -> (
    tempfile::TempDir,
    ImportAnalyzeRequest,
    Result<acacia_asset::ImportAnalysis, AssetRegistryError>,
) {
    let dir = tempfile::tempdir().unwrap();
    let asset_root = dir.path().canonicalize().unwrap();
    let source = asset_root.join("blocks.acaciadata");
    fs::write(&source, format!("type = \"{TILESET_3D_TYPE_NAME}\"\n{body}")).unwrap();
    let tileset_id = AssetId::new();
    let tileset_key = acacia_asset::AssetKey::project("assets/blocks.acaciadata").unwrap();
    let mut keys = BTreeMap::from([(tileset_key.clone(), tileset_id)]);
    for (reference, id) in known {
        keys.insert(acacia_asset::AssetKey::parse(*reference).unwrap(), *id);
    }
    let analyze = ImportAnalyzeRequest::new(
        tileset_id,
        tileset_key,
        source.to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        keys,
    )
    .unwrap();
    let analysis = AcaciaDataImporter::test_default().analyze(&analyze);
    (dir, analyze, analysis)
}

#[test]
fn tileset3d_scene_tile_without_parts_bakes_its_scene_as_a_dependency() {
    let scene_id = AssetId::new();
    let scene_reference = "project://assets/scenes/door.acacia";
    let body = format!("[[tiles]]\nid = 4\nscene = \"{scene_reference}\"\ndraw = false\n");
    let (dir, analyze, analysis) = analyze_tileset3d(&body, &[(scene_reference, scene_id)]);
    let analysis = analysis.unwrap();
    assert_eq!(analysis.asset_dependencies(), [scene_id]);

    let importer = AcaciaDataImporter::test_default();
    let execute =
        acacia_import_test_support::test_execute_request(&importer, &analyze, &analysis, &dir.path().join("cache"));
    let result = importer.execute(&execute, &mut ()).unwrap();

    assert_eq!(result.outputs[0].dependencies, [scene_id]);
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let value = acacia_binary::binary_value::decode(&bytes).unwrap();
    let tile = &value["tiles"][0];
    assert_eq!(
        tile.get("scene").and_then(acacia_binary::Value::as_str),
        Some(scene_id.to_string().as_str())
    );
    assert_eq!(tile.get("draw").and_then(acacia_binary::Value::as_bool), Some(false));
}

#[test]
fn tileset3d_scene_must_name_an_asset_the_project_has() {
    let body = "[[tiles]]\nid = 4\nscene = \"project://assets/scenes/gone.acacia\"\n";
    let (_dir, _, analysis) = analyze_tileset3d(body, &[]);
    let error = analysis.unwrap_err();
    assert_eq!(error.import_field(), Some("tiles[0].scene"), "{error}");
    assert!(error.to_string().contains("names no asset in the project"), "{error}");

    let by_id = AssetId::new();
    let body = format!("[[tiles]]\nid = 4\nscene = \"{by_id}\"\n");
    let (_dir, _, analysis) = analyze_tileset3d(&body, &[("project://assets/scenes/door.acacia", by_id)]);
    assert_eq!(analysis.unwrap().asset_dependencies(), [by_id]);
}

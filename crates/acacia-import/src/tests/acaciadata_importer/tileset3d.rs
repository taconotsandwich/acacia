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
        analysis
            .asset_dependencies()
            .iter()
            .copied()
            .collect::<HashSet<_>>(),
        expected
    );
    assert!(analysis.action_variant().contains(TILESET_3D_ACTION));

    let primary = acacia_asset::ImportPrimaryInput::new(
        tileset_id,
        tileset_key,
        acacia_asset::hash_file(&source).unwrap(),
    )
    .unwrap();
    let dependencies = [
        (mesh_id, mesh_reference.to_string()),
        (ramp_id, ramp_reference.to_string()),
        (preview_id, preview_reference.to_string()),
        (material_id, material_reference.clone()),
    ]
    .into_iter()
    .map(|(id, reference)| {
        acacia_asset::ImportAssetDependency::new(id, None, vec![reference]).unwrap()
    })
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
        result.outputs[0]
            .dependencies
            .iter()
            .copied()
            .collect::<HashSet<_>>(),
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
    assert_eq!(
        text(&floor["parts"][0], "material"),
        Some(material_reference)
    );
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
    let error = AcaciaDataImporter::test_default()
        .analyze(&analyze)
        .unwrap_err();
    assert_eq!(
        error.import_field(),
        Some("tiles[0].parts[0].mesh"),
        "{error}"
    );
    assert!(
        error.to_string().contains("nonempty asset reference"),
        "{error}"
    );
}

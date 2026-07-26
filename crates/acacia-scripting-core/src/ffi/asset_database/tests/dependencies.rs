#[cfg(feature = "authoring")]
#[test]
fn dependency_queries_use_project_import_store_generation() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![]);

    let project_dir = std::env::temp_dir().join("acacia_test_asset_db_deps");
    let assets_dir = project_dir.join("assets");
    let _ = std::fs::remove_dir_all(&project_dir);
    std::fs::create_dir_all(&assets_dir).unwrap();
    let target = acacia_asset::ImportTarget::default();

    let material_id = "550e8400-e29b-41d4-a716-446655440001";
    let texture_id = "550e8400-e29b-41d4-a716-446655440002";
    let material_asset_id = material_id.parse().unwrap();
    let texture_asset_id = texture_id.parse().unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(&project_dir).unwrap();
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"
schema = 2

[[assets]]
id = "{material_id}"
path = "assets/materials/hero.mat"
key = "project://assets/materials/hero.mat"
type_name = "Material"
labels = []

[[assets]]
id = "{texture_id}"
path = "assets/textures/hero.png"
key = "project://assets/textures/hero.png"
type_name = "Texture"
labels = []

[assets.importer]
importer_id = "image"

[assets.importer.settings]
"#
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let material_output = savepoint.output_dir().join("material.data");
    let texture_output = savepoint.output_dir().join("texture.data");
    std::fs::write(&material_output, b"material").unwrap();
    std::fs::write(&texture_output, b"texture").unwrap();
    let prepared = savepoint
        .prepare(&[material_output.clone(), texture_output.clone()])
        .unwrap();
    let outputs = prepared
        .outputs()
        .map(|output| output.object_sha256().clone())
        .collect::<Vec<_>>();
    let texture_object_sha256 = outputs[1].clone();
    write
        .manifest_mut(&target)
        .upsert(acacia_asset::ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    material_asset_id,
                    acacia_asset::AssetKey::project("assets/materials/hero.mat").unwrap(),
                    acacia_asset::hash_bytes(b"material source"),
                )
                .unwrap(),
                Vec::new(),
                vec![acacia_asset::ImportAssetDependency::new(
                    texture_asset_id,
                    Some(texture_object_sha256),
                    vec!["assets/textures/hero.png".to_string()],
                )
                .unwrap()],
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "test.material",
                    "1",
                    "1",
                    "acacia-scripting-core-tests",
                    "acacia-test-engine",
                    acacia_asset::ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![acacia_asset::ManifestOutput {
                asset_id: material_asset_id,
                subasset: None,
                type_name: "Material".to_string(),
                object_sha256: outputs[0].clone(),
                dependencies: vec![texture_asset_id],
            }],
        })
        .unwrap();
    write
        .manifest_mut(&target)
        .upsert(acacia_asset::ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    texture_asset_id,
                    acacia_asset::AssetKey::project("assets/textures/hero.png").unwrap(),
                    acacia_asset::hash_bytes(b"texture source"),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "test.texture",
                    "1",
                    "1",
                    "acacia-scripting-core-tests",
                    "acacia-test-engine",
                    acacia_asset::ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![acacia_asset::ManifestOutput {
                asset_id: texture_asset_id,
                subasset: None,
                type_name: "Texture".to_string(),
                object_sha256: outputs[1].clone(),
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();

    set_project_assets_path(assets_dir);

    let path = "materials/hero.mat";
    let mut len: i32 = 0;
    let ptr =
        unsafe { acacia_asset_db_get_dependencies(path.as_ptr(), path.len() as i32, &mut len) };
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert_eq!(json, "[\"textures/hero.png\"]");

    let path = "textures/hero.png";
    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_get_dependents(path.as_ptr(), path.len() as i32, &mut len) };
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert_eq!(json, "[\"materials/hero.mat\"]");

    let _ = std::fs::remove_dir_all(&project_dir);
    update_asset_database(vec![]);
}

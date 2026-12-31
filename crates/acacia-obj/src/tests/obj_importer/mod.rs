use std::collections::BTreeMap;

use super::*;

#[test]
fn importer_algorithm_identity_tracks_shared_writer() {
    assert_eq!(
        OBJ_IMPORTER_ALGORITHM, "typed-payload-emit1",
        "MODEL_IMPORT_ALGORITHM, the import cache's invalidation key, stays at emit1 like the \
         format versions until the model format is released; a change to the written bytes \
         leaves cached imports to be re-imported by hand"
    );
}

fn analyze_request(source: &Path, asset_root: &Path) -> ImportAnalyzeRequest {
    let source = source.canonicalize().unwrap();
    let asset_root = asset_root.canonicalize().unwrap();
    let asset_id = acacia_core::AssetId::new();
    let source_key = acacia_asset::AssetKey::project("assets/test.obj").unwrap();
    ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy(),
        asset_root.to_string_lossy(),
        acacia_model_import::model_import_settings_schema(model_import_capabilities()).defaults(),
        acacia_asset::ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap()
}

#[test]
fn referenced_mtl_files_reads_mtllib_lines() {
    let obj = b"mtllib cube.mtl\no Cube\nmtllib extra.mtl cube.mtl\nv 0 0 0\n";
    assert_eq!(
        referenced_mtl_files(obj),
        vec!["cube.mtl".to_string(), "extra.mtl".to_string()]
    );
}

#[test]
fn referenced_mtl_files_ignores_non_mtllib() {
    let obj = b"# mtllib comment\nusemtl cube.mtl\nv 0 0 0\n";
    assert!(referenced_mtl_files(obj).is_empty());
}

#[test]
fn resolve_relative_joins_against_base() {
    let base = Path::new("/models");
    assert_eq!(
        resolve_relative(Some(base), "textures\\color.png"),
        Some(PathBuf::from("/models/textures/color.png"))
    );
    assert_eq!(
        resolve_relative(Some(base), "/abs/color.png"),
        Some(PathBuf::from("/abs/color.png"))
    );
    assert_eq!(resolve_relative(Some(base), "   "), None);
}

#[test]
fn material_library_paths_use_only_declared_mtllib_entries() {
    let dir = tempfile::tempdir().expect("tempdir");
    let asset_root = dir.path().canonicalize().unwrap();
    let source = dir.path().join("prop.obj");
    let shared = dir.path().join("shared.mtl");
    fs::write(&shared, "newmtl Shared\n").expect("write mtl");

    let paths = material_library_paths(&source, b"mtllib shared.mtl\nv 0 0 0\n", &asset_root).unwrap();
    assert_eq!(paths, vec![fs::canonicalize(&shared).unwrap()]);
    assert!(
        material_library_paths(&source, b"v 0 0 0\n", &asset_root)
            .unwrap()
            .is_empty()
    );
}

/// `model_input_files` walks the `mtllib` -> `.mtl` -> `map_*` chain and
/// reports the `.mtl` and each texture image as filesystem paths. This is
/// exactly the set `import` registers, so the action identity matches.
#[test]
fn model_input_files_reports_mtl_and_texture_chain() {
    let dir = tempfile::tempdir().expect("tempdir");
    let asset_root = dir.path().canonicalize().unwrap();
    let obj = dir.path().join("cube.obj");
    fs::write(&obj, "mtllib cube.mtl\nusemtl Red\nv 0 0 0\n").expect("write obj");
    fs::write(
        dir.path().join("cube.mtl"),
        "newmtl Red\nKd 0.8 0.1 0.1\nmap_Kd diffuse.png\n",
    )
    .expect("write mtl");
    fs::write(dir.path().join("diffuse.png"), b"not-a-real-png").expect("write png");

    let inputs = model_input_files(&obj, &asset_root).unwrap();
    assert!(
        inputs.contains(&fs::canonicalize(dir.path().join("cube.mtl")).unwrap()),
        "mtl must be reported: {inputs:?}"
    );
    assert!(
        inputs.contains(&fs::canonicalize(dir.path().join("diffuse.png")).unwrap()),
        "map_Kd texture must be reported: {inputs:?}"
    );
}

#[test]
fn model_input_files_rejects_missing_texture() {
    let dir = tempfile::tempdir().expect("tempdir");
    let asset_root = dir.path().canonicalize().unwrap();
    let obj = dir.path().join("cube.obj");
    fs::write(&obj, "mtllib cube.mtl\nusemtl Red\nv 0 0 0\n").expect("write obj");
    fs::write(dir.path().join("cube.mtl"), "newmtl Red\nKd 1 1 1\nmap_Kd absent.png\n").expect("write mtl");

    let error = model_input_files(&obj, &asset_root).unwrap_err();
    assert!(error.to_string().contains("absent.png"));
}

#[test]
fn analysis_rejects_material_library_outside_asset_root_before_reading() {
    let project = tempfile::tempdir().expect("tempdir");
    let project = project.path().canonicalize().unwrap();
    let asset_root = project.join("assets");
    fs::create_dir(&asset_root).unwrap();
    let obj = asset_root.join("cube.obj");
    fs::write(&obj, "mtllib ../outside.mtl\nv 0 0 0\n").unwrap();
    fs::write(project.join("outside.mtl"), "newmtl Outside\n").unwrap();

    let error = model_input_files(&obj, &asset_root).expect_err("analysis must reject an out-of-root material library");
    assert!(error.to_string().contains("outside model asset root"));
}

#[test]
fn analysis_rejects_texture_outside_asset_root_before_reading() {
    let project = tempfile::tempdir().expect("tempdir");
    let project = project.path().canonicalize().unwrap();
    let asset_root = project.join("assets");
    fs::create_dir(&asset_root).unwrap();
    let obj = asset_root.join("cube.obj");
    fs::write(&obj, "mtllib cube.mtl\nusemtl Red\nv 0 0 0\n").unwrap();
    fs::write(
        asset_root.join("cube.mtl"),
        "newmtl Red\nKd 1 1 1\nmap_Kd ../outside.png\n",
    )
    .unwrap();
    fs::write(project.join("outside.png"), b"outside").unwrap();

    let error = model_input_files(&obj, &asset_root).expect_err("analysis must reject an out-of-root texture");
    assert!(error.to_string().contains("outside model asset root"));
}

#[test]
fn analysis_rejects_nonregular_material_library_before_reading() {
    let project = tempfile::tempdir().expect("tempdir");
    let project = project.path().canonicalize().unwrap();
    let asset_root = project.join("assets");
    fs::create_dir(&asset_root).unwrap();
    let obj = asset_root.join("cube.obj");
    fs::write(&obj, "mtllib directory.mtl\nv 0 0 0\n").unwrap();
    fs::create_dir(asset_root.join("directory.mtl")).unwrap();

    let error = model_input_files(&obj, &asset_root).expect_err("analysis must reject a nonregular material library");
    assert!(error.to_string().contains("must be a regular file"));
}

#[test]
fn analysis_declares_material_library_source() {
    let dir = tempfile::tempdir().expect("tempdir");
    let obj = dir.path().join("cube.obj");
    let mtl = dir.path().join("cube.mtl");
    fs::write(&obj, "mtllib cube.mtl\nv 0 0 0\n").expect("write obj");
    fs::write(&mtl, "newmtl Material\n").expect("write mtl");

    let analysis = ObjImporter
        .analyze(&analyze_request(&obj, dir.path()))
        .expect("analyze OBJ");
    assert!(analysis.source_inputs().contains(&fs::canonicalize(mtl).unwrap()));
}

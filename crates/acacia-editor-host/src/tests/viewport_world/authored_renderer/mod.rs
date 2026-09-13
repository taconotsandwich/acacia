use super::*;

const RENDERER_ASSET_ID: &str = "1b90585d-16a8-4d97-b2a2-816aa7b422bc";
const BLOOM_FEATURE_ID: &str = "a0a4fa2d-fd81-4db4-9feb-d4f8c8fce7c6";

fn write_file(project_dir: &Path, relative: &str, contents: &str) {
    let path = project_dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

/// Author a Camera3D renderer project: an `acacia.toml` enabling the 3D
/// render package, an asset registry mapping the renderer and one bloom
/// feature, both feature/renderer `.acaciadata` files, and the render
/// pipeline settings selecting the renderer as the default Camera3D renderer.
fn write_3d_bloom_project(project_dir: &Path) {
    write_file(
        project_dir,
        "acacia.toml",
        r#"
[project]
name = "authored-renderer-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering3d"]
"#,
    );

    let asset_entry = |id: &str, path: &str, type_name: &str| {
        format!(
            "\n[[assets]]\nid = \"{id}\"\npath = \"{path}\"\nkey = \"project://{path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n"
        )
    };
    let registry = AssetRegistry::from_toml(&format!(
        "schema = 2\n{}{}",
        asset_entry(
            RENDERER_ASSET_ID,
            "assets/rendering/default_renderer.acaciadata",
            "AcaciaRendererAsset3D"
        ),
        asset_entry(
            BLOOM_FEATURE_ID,
            "assets/rendering/feature_bloom.acaciadata",
            "AcaciaBloomFeature"
        ),
    ))
    .unwrap();
    let mut writer = ProjectImportStore::begin_write(project_dir).unwrap();
    *writer.registry_mut() = registry;
    writer.commit().unwrap();

    write_file(
        project_dir,
        "assets/rendering/feature_bloom.acaciadata",
        "type = \"AcaciaBloomFeature\"\norder = 10\n",
    );
    write_file(
        project_dir,
        "assets/rendering/default_renderer.acaciadata",
        &format!("type = \"AcaciaRendererAsset3D\"\nfeature_assets = [\"{BLOOM_FEATURE_ID}\"]\n"),
    );
    write_file(
        project_dir,
        "settings/project/render_pipeline.acaciadata",
        &format!(
            "type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_renderer = \"{RENDERER_ASSET_ID}\"\n"
        ),
    );
}

#[test]
fn compiles_authored_3d_renderer_with_expected_feature() {
    let dir = tempfile::tempdir().unwrap();
    write_3d_bloom_project(dir.path());

    let config = compile_project_renderer(dir.path())
        .expect("authored renderer compiles")
        .expect("authored renderer is present");

    assert_eq!(config.asset_type.as_deref(), Some("AcaciaRendererAsset3D"));
    assert_eq!(config.features.len(), 1);
    assert_eq!(config.features[0].id, "acacia::bloom");
}

#[cfg(feature = "editor-package-acacia-editor")]
#[test]
fn editor_default_3d_renderer_document_compiles() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    let mut state = acacia_editor::state::EditorState::default();
    let (_, service) =
        acacia_editor::project::create_project_into_state(&mut state, &project_dir, None).unwrap();

    let schema = acacia_editor::data_fields::builtin_engine_data_schema("AcaciaRendererAsset3D")
        .expect("3D renderer schema");
    let fields = schema
        .fields
        .iter()
        .map(|field| {
            serde_json::json!({
                "name": &field.key,
                "tomlKey": &field.key,
                "type": &field.ty,
            })
        })
        .collect::<Vec<_>>();
    let manifest = serde_json::json!({
        "schemaVersion": 1,
        "types": [{
            "fullName": &schema.full_name,
            "name": &schema.name,
            "typeId": schema.type_id,
            "fields": fields,
        }],
    });
    let scripts_dir = project_dir.join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(
        scripts_dir.join(acacia_editor::data_fields::DATA_MANIFEST_FILE),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();

    let (relative_path, _) = acacia_editor::project::create_data_asset(
        &service,
        &mut state,
        "AcaciaRendererAsset3D",
        "DefaultRenderer",
    )
    .unwrap();
    let source = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
    let renderer: Table = toml::from_str(&source).unwrap();
    let config = compile_authored_renderer(&renderer, |reference| {
        Err(format!(
            "default renderer unexpectedly references feature {reference}"
        ))
    })
    .expect("editor-authored default renderer compiles");

    assert_eq!(config.rendering_path, Some(0));
}

#[test]
fn unauthored_project_compiles_to_none() {
    let dir = tempfile::tempdir().unwrap();
    write_file(
        dir.path(),
        "acacia.toml",
        r#"
[project]
name = "renderer-less"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering3d"]
"#,
    );

    assert!(
        compile_project_renderer(dir.path())
            .expect("absent renderer settings must not error")
            .is_none(),
        "a project that authors no renderer must compile to no config"
    );
}

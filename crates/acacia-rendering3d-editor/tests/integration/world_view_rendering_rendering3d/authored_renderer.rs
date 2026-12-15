use acacia_asset::{AssetRegistry, ProjectImportStore};
use acacia_rendering_editor::viewport_world::authored_renderer::compile_project_renderer;
use std::path::Path;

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
    let schema = acacia_asset::REGISTRY_SCHEMA;
    let registry = AssetRegistry::from_toml(&format!(
        "schema = {schema}\n{}{}",
        asset_entry(
            RENDERER_ASSET_ID,
            "assets/rendering/default_renderer.acaciadata",
            "AcaciaRenderer3DAsset"
        ),
        asset_entry(
            BLOOM_FEATURE_ID,
            "assets/rendering/feature_bloom.acaciadata",
            "AcaciaBloomFeatureAsset"
        ),
    ))
    .unwrap();
    let mut writer = ProjectImportStore::begin_write(project_dir).unwrap();
    *writer.registry_mut() = registry;
    writer.commit().unwrap();

    write_file(
        project_dir,
        "assets/rendering/feature_bloom.acaciadata",
        "type = \"AcaciaBloomFeatureAsset\"\norder = 10\n",
    );
    write_file(
        project_dir,
        "assets/rendering/default_renderer.acaciadata",
        &format!("type = \"AcaciaRenderer3DAsset\"\nfeature_assets = [\"{BLOOM_FEATURE_ID}\"]\n"),
    );
    write_file(
        project_dir,
        "settings/project/render_pipeline.acaciadata",
        &format!("type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_renderer = \"{RENDERER_ASSET_ID}\"\n"),
    );
}

#[test]
fn compiles_authored_3d_renderer_with_expected_feature() {
    let dir = tempfile::tempdir().unwrap();
    write_3d_bloom_project(dir.path());

    let config = compile_project_renderer(dir.path())
        .expect("authored renderer compiles")
        .expect("authored renderer is present");

    assert_eq!(config.asset_type.as_deref(), Some("AcaciaRenderer3DAsset"));
    assert_eq!(config.features.len(), 1);
    assert_eq!(config.features[0].id, "acacia::bloom");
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

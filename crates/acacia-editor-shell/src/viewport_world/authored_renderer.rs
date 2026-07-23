//! Compile the project's authored camera renderer into the pipeline config the
//! Game View applies, giving editor play mode the same authored-renderer
//! treatment built players get at boot.
//!
//! This mirrors acacia-build's boot-time renderer bake
//! (`runtime_manifest::compile_project_renderer_payload`): the same settings
//! file, the same 2D-vs-3D selection, the same registry-resolved feature refs,
//! and the same shared `compile_authored_renderer` compiler. The build side is
//! not importable here, so the small registry/read helpers are replicated while
//! the compile itself reuses the shared engine API.

use std::path::Path;

use acacia_app::SettingsProvider;
use acacia_asset::AssetRegistry;
use acacia_binary::Table;
use acacia_core::AssetId;
use acacia_project::manifest::ProjectManifest;
use acacia_render::camera_source::CameraSourceKind;
use acacia_render::config::{compile_authored_renderer, PipelineConfig};
use acacia_render::settings::RenderPipelineSettings;

/// Compile the project's selected camera renderer into the pipeline config the
/// Game View merges once per project load. Resolves the renderer asset the
/// `render_pipeline` project settings name for this project's camera dimension,
/// then its feature assets, through the project asset registry, and runs the
/// render crate's authoring compiler.
///
/// Returns `Ok(None)` when the project authors no renderer for the selected
/// dimension (settings file absent or the named renderer is empty), so an
/// unauthored project is a no-op.
pub(crate) fn compile_project_renderer(
    project_root: &Path,
) -> Result<Option<PipelineConfig>, String> {
    let settings_path = project_root.join("settings/project/render_pipeline.acaciadata");
    if !settings_path.is_file() {
        return Ok(None);
    }
    let settings_table = read_data_table(&settings_path)?;
    let settings = RenderPipelineSettings::from_value_table(&settings_table)
        .map_err(|error| format!("invalid render_pipeline settings: {error}"))?;

    let source = if project_is_2d_only(project_root)? {
        CameraSourceKind::Camera2D
    } else {
        CameraSourceKind::Camera3D
    };
    let renderer_ref = settings.default_renderer_for_source(source).trim();
    if renderer_ref.is_empty() {
        return Ok(None);
    }

    let registry = load_project_registry(project_root)?;
    let renderer_table = resolve_asset_table(&registry, project_root, renderer_ref)?;
    let config = compile_authored_renderer(&renderer_table, |feature_ref| {
        resolve_asset_table(&registry, project_root, feature_ref)
    })
    .map_err(|error| format!("failed to compile project renderer '{renderer_ref}': {error}"))?;
    Ok(Some(config))
}

/// A project selects the Camera2D renderer when it enables the 2D render package
/// without the 3D one. Mirrors acacia-build's `build_is_2d_only` so the editor's
/// renderer selection matches the pipeline a player would assemble.
fn project_is_2d_only(project_root: &Path) -> Result<bool, String> {
    let manifest = ProjectManifest::load(project_root)
        .map_err(|error| format!("failed to load project manifest: {error}"))?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|error| format!("failed to resolve project packages: {error}"))?;
    Ok(packages.contains("acacia-render2d") && !packages.contains("acacia-render3d"))
}

fn load_project_registry(project_root: &Path) -> Result<AssetRegistry, String> {
    let registry_path = project_root.join("assets.registry");
    if !registry_path.exists() {
        return Ok(AssetRegistry::new());
    }
    let contents = std::fs::read_to_string(&registry_path)
        .map_err(|error| format!("failed to read asset registry: {error}"))?;
    AssetRegistry::from_toml(&contents)
        .map_err(|error| format!("failed to load asset registry: {error}"))
}

/// Resolve an asset reference (an asset-id string) through the project registry
/// to its `.acaciadata` file and parse it into a value table for the compiler.
fn resolve_asset_table(
    registry: &AssetRegistry,
    project_root: &Path,
    reference: &str,
) -> Result<Table, String> {
    let id = reference
        .parse::<AssetId>()
        .map_err(|_| format!("renderer asset reference '{reference}' is not a valid asset id"))?;
    let entry = registry.lookup(id).ok_or_else(|| {
        format!("renderer asset '{reference}' is not registered in assets.registry")
    })?;
    read_data_table(&project_root.join(entry.path()))
}

fn read_data_table(path: &Path) -> Result<Table, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    toml::from_str(&text).map_err(|error| format!("failed to parse {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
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
enabled = ["acacia-render3d"]
"#,
        );

        let asset_entry = |id: &str, path: &str, type_name: &str| {
            format!(
                "\n[[assets]]\nid = \"{id}\"\npath = \"{path}\"\nkey = \"project://{path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n"
            )
        };
        write_file(
            project_dir,
            "assets.registry",
            &format!(
                "schema = 2\n{}{}",
                asset_entry(
                    RENDERER_ASSET_ID,
                    "rendering/default_renderer.acaciadata",
                    "AcaciaRenderer3DAsset"
                ),
                asset_entry(
                    BLOOM_FEATURE_ID,
                    "rendering/feature_bloom.acaciadata",
                    "AcaciaBloomFeature"
                ),
            ),
        );

        write_file(
            project_dir,
            "rendering/feature_bloom.acaciadata",
            "type = \"AcaciaBloomFeature\"\norder = 10\n",
        );
        write_file(
            project_dir,
            "rendering/default_renderer.acaciadata",
            &format!(
                "type = \"AcaciaRenderer3DAsset\"\nfeature_assets = [\"{BLOOM_FEATURE_ID}\"]\n"
            ),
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
enabled = ["acacia-render3d"]
"#,
        );

        assert!(
            compile_project_renderer(dir.path())
                .expect("absent renderer settings must not error")
                .is_none(),
            "a project that authors no renderer must compile to no config"
        );
    }
}

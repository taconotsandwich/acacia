//! Compile the project's authored camera renderer into the pipeline config the
//! scene view and the Game View apply, giving the editor the same
//! authored-renderer treatment built players get at boot.
//!
//! This mirrors acacia-build's boot-time renderer bake
//! (`runtime_manifest::compile_project_renderer_payload`): the same settings
//! file, the same 2D-vs-3D selection, the same registry-resolved feature refs,
//! and the same shared `compile_authored_renderer` compiler.

use std::path::Path;

use acacia_app::SettingsProvider;
use acacia_asset::{AssetRegistry, ProjectImportStore};
use acacia_binary::Table;
use acacia_core::AssetId;
use acacia_project::manifest::ProjectManifest;
use acacia_render::camera_source::CameraSourceKind;
use acacia_render::config::{PipelineConfig, compile_authored_renderer};
use acacia_render::settings::RenderPipelineSettings;

/// Compile the project's selected camera renderer into the pipeline config the
/// scene view and the Game View merge once per project load. Resolves the
/// renderer asset the `render_pipeline` project settings name for this
/// project's camera dimension, then its feature assets, through the project
/// asset registry, and runs the render crate's authoring compiler.
///
/// Returns `Ok(None)` when the project authors no renderer for the selected
/// dimension (settings file absent or the named renderer is empty), so an
/// unauthored project is a no-op.
pub fn compile_project_renderer(project_root: &Path) -> Result<Option<PipelineConfig>, String> {
    let settings_path = project_root.join("settings/project/render_pipeline.acaciadata");
    if !settings_path.is_file() {
        return Ok(None);
    }
    let settings_table = read_data_table(&settings_path)?;
    let settings = RenderPipelineSettings::from_settings_table(&settings_table)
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

    let store = ProjectImportStore::open(project_root)
        .map_err(|error| format!("failed to load project import store: {error}"))?;
    let registry = store.registry();
    let renderer_table = resolve_asset_table(registry, project_root, renderer_ref)?;
    let config = compile_authored_renderer(&renderer_table, |feature_ref| {
        resolve_asset_table(registry, project_root, feature_ref)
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
    Ok(packages.contains("acacia-rendering2d") && !packages.contains("acacia-rendering3d"))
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
    let entry = registry
        .lookup(id)
        .ok_or_else(|| format!("renderer asset '{reference}' is not registered"))?;
    read_data_table(&project_root.join(entry.path()))
}

fn read_data_table(path: &Path) -> Result<Table, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    toml::from_str(&text).map_err(|error| format!("failed to parse {}: {error}", path.display()))
}

#[cfg(test)]
#[path = "../tests/viewport_world/authored_renderer/mod.rs"]
mod tests;

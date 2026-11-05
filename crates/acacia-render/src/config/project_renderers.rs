use std::path::Path;

use acacia_app::SettingsProvider;
use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore};
use acacia_binary::Table;
use acacia_core::AssetId;
use acacia_loader::{BakedRenderer, RendererManifest};

use super::{PipelineConfig, authored_feature_required_package, compile_authored_renderer};
use crate::camera_source::CameraSourceKind;
use crate::settings::RenderPipelineSettings;
use crate::{Renderer2DId, Renderer3DId};

/// Bake the camera renderers of the project at `project_dir` for a game that
/// enables `engine_packages`. Every registered renderer of a camera kind the
/// game draws is baked, together with the kind's default from the
/// `render_pipeline` project settings. Each renderer and its feature assets
/// resolve through the project asset registry and go through the authoring
/// compiler. A kind with no default bakes none, and the runtime keeps its
/// plugin-assembled default pipeline for it.
pub fn compile_project_renderers(
    project_dir: &Path,
    target: &ImportTarget,
    engine_packages: &[String],
) -> Result<RendererManifest, String> {
    let settings_path = project_dir.join("settings/project/render_pipeline.acaciadata");
    let settings = if settings_path.is_file() {
        let settings_table = read_data_table(&settings_path)?;
        RenderPipelineSettings::from_settings_table(&settings_table)
            .map_err(|error| format!("invalid render_pipeline settings: {error}"))?
    } else {
        RenderPipelineSettings::default()
    };
    let store = ProjectImportStore::open(project_dir)
        .map_err(|error| format!("failed to load project import store: {error}"))?;

    let mut manifest = RendererManifest::default();
    let mut ids = Vec::new();
    for source in [CameraSourceKind::Camera3D, CameraSourceKind::Camera2D] {
        if !draws(engine_packages, source) {
            continue;
        }
        let asset_type = match source {
            CameraSourceKind::Camera3D => Renderer3DId::ASSET_TYPE,
            CameraSourceKind::Camera2D => Renderer2DId::ASSET_TYPE,
        };
        ids.extend(
            store
                .registry()
                .all_entries()
                .iter()
                .filter(|entry| short_type_name(entry.type_name()) == asset_type)
                .map(|entry| entry.id()),
        );
        let default = settings.default_renderer_for_source(source).trim();
        if default.is_empty() {
            continue;
        }
        let default = parse_asset_reference(default)?;
        ids.push(default);
        match source {
            CameraSourceKind::Camera3D => manifest.default_camera3d = Some(default),
            CameraSourceKind::Camera2D => manifest.default_camera2d = Some(default),
        }
    }
    ids.sort_by_key(|id| id.uuid());
    ids.dedup();
    if ids.is_empty() {
        return Ok(manifest);
    }

    if store.manifest(target).is_none() {
        return Err(format!(
            "project import store has no manifest for target '{}'",
            target.cache_key()
        ));
    }
    for id in ids {
        let pipeline =
            compile_project_renderer(project_dir, store.registry(), engine_packages, id)?;
        manifest.renderers.push(BakedRenderer { id, pipeline });
    }
    Ok(manifest)
}

/// Compile renderer `id` and its feature assets to a binary pipeline payload.
fn compile_project_renderer(
    project_dir: &Path,
    registry: &AssetRegistry,
    engine_packages: &[String],
    id: AssetId,
) -> Result<Vec<u8>, String> {
    let renderer_table = registered_asset_table(registry, project_dir, id)?;
    let config = compile_authored_renderer(&renderer_table, |feature_ref| {
        parse_asset_reference(feature_ref)
            .and_then(|feature| registered_asset_table(registry, project_dir, feature))
    })
    .map_err(|error| format!("failed to compile project renderer '{id}': {error}"))?;
    validate_renderer_packages(engine_packages, &config, id)?;
    config
        .to_binary()
        .map_err(|error| format!("failed to encode compiled project renderer '{id}': {error}"))
}

/// Reject a compiled renderer the game cannot honor at runtime, before its
/// payload is baked into the manifest.
///
/// Every authored feature's concrete `RenderFeature` is implemented by exactly
/// one engine package (the render catalog records which). If the game has not
/// enabled that package, the runtime's boot-time feature builder has no way to
/// construct the feature -- the authored renderer would fail at player startup
/// rather than at build. So catch it here with an actionable message.
fn validate_renderer_packages(
    engine_packages: &[String],
    config: &PipelineConfig,
    renderer: AssetId,
) -> Result<(), String> {
    for feature in &config.features {
        let Some(required) = authored_feature_required_package(&feature.id) else {
            continue;
        };
        if !engine_packages.iter().any(|package| package == required) {
            return Err(format!(
                "project renderer '{renderer}' authors feature '{feature_id}', whose \
                 implementation ships in the '{required}' engine package, but this build does \
                 not enable it. Either add the '{required}' package to the build, or remove \
                 '{feature_id}' from the authored renderer.",
                feature_id = feature.id,
            ));
        }
    }
    Ok(())
}

/// Whether a game draws cameras of kind `source`: Camera2D when it enables the
/// 2D render package, Camera3D unless it enables that package without the 3D
/// one. This mirrors the runtime's `RuntimeConfig::is_2d_only`, so the
/// renderers baked match the pipelines the player assembles.
fn draws(engine_packages: &[String], source: CameraSourceKind) -> bool {
    let has = |id: &str| engine_packages.iter().any(|package| package == id);
    match source {
        CameraSourceKind::Camera2D => has("acacia-rendering2d"),
        CameraSourceKind::Camera3D => has("acacia-rendering3d") || !has("acacia-rendering2d"),
    }
}

/// A registry type name without the managed namespace authored data may carry.
fn short_type_name(type_name: &str) -> &str {
    type_name
        .strip_prefix("Acacia.Engine.")
        .unwrap_or(type_name)
}

fn parse_asset_reference(reference: &str) -> Result<AssetId, String> {
    reference
        .parse::<AssetId>()
        .map_err(|_| format!("renderer asset reference '{reference}' is not a valid asset id"))
}

/// Resolve an asset through the project registry to its `.acaciadata` file and
/// parse it into a binary value table for the renderer compiler.
fn registered_asset_table(
    registry: &AssetRegistry,
    project_dir: &Path,
    id: AssetId,
) -> Result<Table, String> {
    let entry = registry.lookup(id).ok_or_else(|| {
        format!("renderer asset '{id}' is not registered in the project import registry")
    })?;
    read_data_table(&project_dir.join(entry.path()))
}

fn read_data_table(path: &Path) -> Result<Table, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    toml::from_str(&text).map_err(|error| format!("failed to parse {}: {error}", path.display()))
}

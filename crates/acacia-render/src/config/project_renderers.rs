use std::path::{Path, PathBuf};

use acacia_app::{SettingsError, SettingsProvider};
use acacia_asset::{AssetRegistry, AssetRegistryError, ImportTarget, ProjectImportStore};
use acacia_binary::Table;
use acacia_core::AssetId;
use acacia_loader::{BakedQualityLevel, BakedRenderer, RendererManifest};

use super::{AcaciaRendererConfig, RenderConfigError, authored_feature_required_package, compile_authored_renderer};
use crate::camera_source::CameraSourceKind;
use crate::settings::{AcaciaRenderPipelineAsset, AcaciaRenderQualityLevel};
use crate::{AcaciaRenderer2DId, AcaciaRenderer3DId};

/// Errors produced while compiling a project's authored camera renderers into a
/// baked [`RendererManifest`].
#[derive(Debug, thiserror::Error)]
pub enum ProjectRendererCompileError {
    #[error("failed to read {}: {source}", path.display())]
    ReadFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse {}: {source}", path.display())]
    ParseToml {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("invalid render_pipeline settings: {0}")]
    InvalidSettings(#[source] SettingsError),
    #[error("failed to load project import store: {0}")]
    ImportStore(#[source] AssetRegistryError),
    #[error("renderer asset reference '{reference}' is not a valid asset id")]
    InvalidAssetReference { reference: String },
    #[error("project import store has no manifest for target '{target}'")]
    MissingTargetManifest { target: String },
    #[error("renderer asset '{id}' is not registered in the project import registry")]
    UnregisteredAsset { id: AssetId },
    #[error("failed to compile project renderer '{id}': {source}")]
    CompileRenderer {
        id: AssetId,
        #[source]
        source: RenderConfigError,
    },
    #[error(
        "project renderer '{renderer}' authors feature '{feature_id}', whose implementation \
         ships in the '{required_package}' engine package, but this build does not enable it. \
         Either add the '{required_package}' package to the build, or remove '{feature_id}' \
         from the authored renderer."
    )]
    MissingRequiredPackage {
        renderer: AssetId,
        feature_id: String,
        required_package: &'static str,
    },
    #[error("failed to encode compiled project renderer '{id}': {source}")]
    EncodeRenderer {
        id: AssetId,
        #[source]
        source: RenderConfigError,
    },
}

/// Bake the camera renderers of the project at `project_dir` for a game that
/// enables `engine_packages`. Every registered renderer of a camera kind the
/// game draws is baked, together with the kind's default from the
/// `render_pipeline` project settings. Each renderer and its feature assets
/// resolve through the project asset registry and go through the authoring
/// compiler. A kind with no default bakes none, and the runtime keeps its
/// plugin-assembled default pipeline for it. Each quality level bakes its
/// defaults of the kinds the game draws and its substitutions of their
/// renderers; a substitute must be a registered renderer of the same kind.
pub fn compile_project_renderers(
    project_dir: &Path,
    target: &ImportTarget,
    engine_packages: &[String],
) -> Result<RendererManifest, ProjectRendererCompileError> {
    let settings_path = project_dir.join("settings/project/render_pipeline.acaciadata");
    let settings = if settings_path.is_file() {
        let settings_table = read_data_table(&settings_path)?;
        AcaciaRenderPipelineAsset::from_settings_table(&settings_table)
            .map_err(ProjectRendererCompileError::InvalidSettings)?
    } else {
        AcaciaRenderPipelineAsset::default()
    };
    let store = ProjectImportStore::open(project_dir).map_err(ProjectRendererCompileError::ImportStore)?;

    let mut manifest = RendererManifest::default();
    let mut drawn = Vec::new();
    let mut ids = Vec::new();
    for source in [CameraSourceKind::Camera3D, CameraSourceKind::Camera2D] {
        if !source.is_drawn(engine_packages) {
            continue;
        }
        let asset_type = match source {
            CameraSourceKind::Camera3D => AcaciaRenderer3DId::ASSET_TYPE,
            CameraSourceKind::Camera2D => AcaciaRenderer2DId::ASSET_TYPE,
        };
        drawn.extend(
            store
                .registry()
                .all_entries()
                .iter()
                .filter(|entry| short_type_name(entry.type_name()) == asset_type)
                .map(|entry| (entry.id(), source)),
        );
        let default = settings.default_renderer_for_source(source).trim();
        if default.is_empty() {
            continue;
        }
        let default = parse_asset_reference(default)?;
        ids.push(default);
        manifest.defaults.push(default);
    }
    for level in &settings.quality_levels {
        let level = bake_quality_level(level, engine_packages, &drawn, store.registry())?;
        ids.extend(&level.defaults);
        ids.extend(level.substitutions.iter().map(|(_, substitute)| *substitute));
        manifest.quality_levels.push(level);
    }
    ids.extend(drawn.iter().map(|(id, _)| *id));
    ids.sort_by_key(|id| id.value());
    ids.dedup();
    if ids.is_empty() {
        return Ok(manifest);
    }

    if store.manifest(target).is_none() {
        return Err(ProjectRendererCompileError::MissingTargetManifest {
            target: target.cache_key().to_owned(),
        });
    }
    for id in ids {
        let pipeline = compile_project_renderer(project_dir, store.registry(), engine_packages, id)?;
        manifest.renderers.push(BakedRenderer { id, pipeline });
    }
    Ok(manifest)
}

/// The renderers quality `level` selects in a game that enables
/// `engine_packages` and draws the `drawn` renderers, each with its kind.
/// A substitution of a renderer the game does not draw is left out.
fn bake_quality_level(
    level: &AcaciaRenderQualityLevel,
    engine_packages: &[String],
    drawn: &[(AssetId, CameraSourceKind)],
    registry: &AssetRegistry,
) -> Result<BakedQualityLevel, ProjectRendererCompileError> {
    let mut baked = BakedQualityLevel::default();
    for source in [CameraSourceKind::Camera3D, CameraSourceKind::Camera2D] {
        if !source.is_drawn(engine_packages) {
            continue;
        }
        if let Some(default) = level.default_renderer_for_source(source) {
            baked.defaults.push(parse_asset_reference(default.trim())?);
        }
    }
    let kind = |id: AssetId| drawn.iter().find(|(drawn, _)| *drawn == id).map(|(_, kind)| *kind);
    for (renderer, substitute) in level.renderer_substitutions() {
        let renderer = parse_asset_reference(renderer.trim())?;
        let substitute = parse_asset_reference(substitute.trim())?;
        for id in [renderer, substitute] {
            if registry.lookup(id).is_none() {
                return Err(ProjectRendererCompileError::UnregisteredAsset { id });
            }
        }
        let Some(renderer_kind) = kind(renderer) else {
            continue;
        };
        if kind(substitute) != Some(renderer_kind) {
            return Err(ProjectRendererCompileError::CompileRenderer {
                id: renderer,
                source: RenderConfigError::SubstituteOfAnotherKind { renderer, substitute },
            });
        }
        baked.substitutions.push((renderer, substitute));
    }
    Ok(baked)
}

/// Compile renderer `id` and its feature assets to a binary pipeline payload.
fn compile_project_renderer(
    project_dir: &Path,
    registry: &AssetRegistry,
    engine_packages: &[String],
    id: AssetId,
) -> Result<Vec<u8>, ProjectRendererCompileError> {
    let renderer_table = registered_asset_table(registry, project_dir, id)?;
    let config = compile_authored_renderer(&renderer_table, |feature_ref| {
        parse_asset_reference(feature_ref)
            .and_then(|feature| registered_asset_table(registry, project_dir, feature))
            .map_err(|error| Box::new(error) as Box<dyn std::error::Error + Send + Sync>)
    })
    .map_err(|source| ProjectRendererCompileError::CompileRenderer { id, source })?;
    validate_renderer_packages(engine_packages, &config, id)?;
    config
        .to_binary()
        .map_err(|source| ProjectRendererCompileError::EncodeRenderer { id, source })
}

/// Reject a compiled renderer the game cannot honor at runtime, before its
/// payload is baked into the manifest.
///
/// Every authored feature's concrete `AcaciaRenderFeature` is implemented by exactly
/// one engine package (the render catalog records which). If the game has not
/// enabled that package, the runtime's boot-time feature builder has no way to
/// construct the feature -- the authored renderer would fail at player startup
/// rather than at build. So catch it here with an actionable message.
fn validate_renderer_packages(
    engine_packages: &[String],
    config: &AcaciaRendererConfig,
    renderer: AssetId,
) -> Result<(), ProjectRendererCompileError> {
    for feature in &config.features {
        let Some(required_package) = authored_feature_required_package(&feature.id) else {
            continue;
        };
        if !engine_packages.iter().any(|package| package == required_package) {
            return Err(ProjectRendererCompileError::MissingRequiredPackage {
                renderer,
                feature_id: feature.id.clone(),
                required_package,
            });
        }
    }
    Ok(())
}

/// A registry type name without the managed namespace authored data may carry.
fn short_type_name(type_name: &str) -> &str {
    type_name.rsplit('.').next().unwrap_or(type_name)
}

fn parse_asset_reference(reference: &str) -> Result<AssetId, ProjectRendererCompileError> {
    reference
        .parse::<AssetId>()
        .map_err(|_| ProjectRendererCompileError::InvalidAssetReference {
            reference: reference.to_owned(),
        })
}

/// Resolve an asset through the project registry to its `.acaciadata` file and
/// parse it into a binary value table for the renderer compiler.
fn registered_asset_table(
    registry: &AssetRegistry,
    project_dir: &Path,
    id: AssetId,
) -> Result<Table, ProjectRendererCompileError> {
    let entry = registry
        .lookup(id)
        .ok_or(ProjectRendererCompileError::UnregisteredAsset { id })?;
    read_data_table(&project_dir.join(entry.path()))
}

fn read_data_table(path: &Path) -> Result<Table, ProjectRendererCompileError> {
    let text = std::fs::read_to_string(path).map_err(|source| ProjectRendererCompileError::ReadFile {
        path: path.to_path_buf(),
        source,
    })?;
    toml::from_str(&text).map_err(|source| ProjectRendererCompileError::ParseToml {
        path: path.to_path_buf(),
        source,
    })
}

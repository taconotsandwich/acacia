//! Compile the project's authored camera renderer into the pipeline config the
//! scene view and the Game View apply, giving the editor the same
//! authored-renderer treatment built players get at boot.
//!
//! This mirrors acacia-build's boot-time renderer bake
//! (`runtime_manifest::compile_project_renderer_payload`): the same settings
//! file, the same 2D-vs-3D selection, the same registry-resolved feature refs,
//! and the same shared `compile_authored_renderer` compiler.

use std::fmt;
use std::path::{Path, PathBuf};

use acacia_app::{SettingsError, SettingsProvider};
use acacia_asset::{AssetRegistry, AssetRegistryError, ProjectImportStore};
use acacia_binary::Table;
use acacia_core::AssetId;
use acacia_project::manifest::{ManifestError, ProjectManifest};
use acacia_render::camera_source::CameraSourceKind;
use acacia_render::config::{AcaciaRendererConfig, RenderConfigError, compile_authored_renderer};
use acacia_render::settings::AcaciaRenderPipelineAsset;

/// Failure compiling a project's authored camera renderer into a pipeline config.
#[derive(Debug)]
pub enum AuthoredRendererCompileError {
    ReadDataTable {
        path: PathBuf,
        source: std::io::Error,
    },
    ParseDataTable {
        path: PathBuf,
        source: toml::de::Error,
    },
    InvalidSettings(Box<SettingsError>),
    LoadManifest(Box<ManifestError>),
    ResolvePackages(Box<ManifestError>),
    OpenImportStore(Box<AssetRegistryError>),
    InvalidAssetId {
        reference: String,
    },
    UnregisteredAsset {
        reference: String,
    },
    Compile {
        reference: String,
        source: Box<RenderConfigError>,
    },
}

impl fmt::Display for AuthoredRendererCompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadDataTable { path, source } => write!(f, "failed to read {}: {source}", path.display()),
            Self::ParseDataTable { path, source } => write!(f, "failed to parse {}: {source}", path.display()),
            Self::InvalidSettings(source) => write!(f, "invalid render_pipeline settings: {source}"),
            Self::LoadManifest(source) => write!(f, "failed to load project manifest: {source}"),
            Self::ResolvePackages(source) => write!(f, "failed to resolve project packages: {source}"),
            Self::OpenImportStore(source) => write!(f, "failed to load project import store: {source}"),
            Self::InvalidAssetId { reference } => {
                write!(f, "renderer asset reference '{reference}' is not a valid asset id")
            }
            Self::UnregisteredAsset { reference } => write!(f, "renderer asset '{reference}' is not registered"),
            Self::Compile { reference, source } => {
                write!(f, "failed to compile project renderer '{reference}': {source}")
            }
        }
    }
}

impl std::error::Error for AuthoredRendererCompileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadDataTable { source, .. } => Some(source),
            Self::ParseDataTable { source, .. } => Some(source),
            Self::InvalidSettings(source) => Some(source.as_ref()),
            Self::LoadManifest(source) | Self::ResolvePackages(source) => Some(source.as_ref()),
            Self::OpenImportStore(source) => Some(source.as_ref()),
            Self::Compile { source, .. } => Some(source.as_ref()),
            Self::InvalidAssetId { .. } | Self::UnregisteredAsset { .. } => None,
        }
    }
}

/// Compile the project's selected camera renderer into the pipeline config the
/// scene view and the Game View merge once per project load. Resolves the
/// renderer asset the `render_pipeline` project settings name for this
/// project's camera dimension, then its feature assets, through the project
/// asset registry, and runs the render crate's authoring compiler.
///
/// Returns `Ok(None)` when the project authors no renderer for the selected
/// dimension (settings file absent or the named renderer is empty), so an
/// unauthored project is a no-op.
pub fn compile_project_renderer(
    project_root: &Path,
) -> Result<Option<AcaciaRendererConfig>, AuthoredRendererCompileError> {
    let settings_path = project_root.join("settings/project/render_pipeline.acaciadata");
    if !settings_path.is_file() {
        return Ok(None);
    }
    let settings_table = read_data_table(&settings_path)?;
    let settings = AcaciaRenderPipelineAsset::from_settings_table(&settings_table)
        .map_err(|error| AuthoredRendererCompileError::InvalidSettings(Box::new(error)))?;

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
        .map_err(|error| AuthoredRendererCompileError::OpenImportStore(Box::new(error)))?;
    let registry = store.registry();
    let renderer_table = resolve_asset_table(registry, project_root, renderer_ref)?;
    let config = compile_authored_renderer(&renderer_table, |feature_ref| {
        resolve_asset_table(registry, project_root, feature_ref).map_err(Into::into)
    })
    .map_err(|source| AuthoredRendererCompileError::Compile {
        reference: renderer_ref.to_owned(),
        source: Box::new(source),
    })?;
    Ok(Some(config))
}

/// A project selects the Camera2D renderer when it enables the 2D render package
/// without the 3D one. Mirrors acacia-build's `build_is_2d_only` so the editor's
/// renderer selection matches the pipeline a player would assemble.
fn project_is_2d_only(project_root: &Path) -> Result<bool, AuthoredRendererCompileError> {
    let manifest = ProjectManifest::load(project_root)
        .map_err(|error| AuthoredRendererCompileError::LoadManifest(Box::new(error)))?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|error| AuthoredRendererCompileError::ResolvePackages(Box::new(error)))?;
    Ok(packages.contains("acacia-rendering2d") && !packages.contains("acacia-rendering3d"))
}

/// Resolve an asset reference (an asset-id string) through the project registry
/// to its `.acaciadata` file and parse it into a value table for the compiler.
fn resolve_asset_table(
    registry: &AssetRegistry,
    project_root: &Path,
    reference: &str,
) -> Result<Table, AuthoredRendererCompileError> {
    let id = reference
        .parse::<AssetId>()
        .map_err(|_| AuthoredRendererCompileError::InvalidAssetId {
            reference: reference.to_owned(),
        })?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| AuthoredRendererCompileError::UnregisteredAsset {
            reference: reference.to_owned(),
        })?;
    read_data_table(&project_root.join(entry.path()))
}

fn read_data_table(path: &Path) -> Result<Table, AuthoredRendererCompileError> {
    let text = std::fs::read_to_string(path).map_err(|source| AuthoredRendererCompileError::ReadDataTable {
        path: path.to_path_buf(),
        source,
    })?;
    toml::from_str(&text).map_err(|source| AuthoredRendererCompileError::ParseDataTable {
        path: path.to_path_buf(),
        source,
    })
}

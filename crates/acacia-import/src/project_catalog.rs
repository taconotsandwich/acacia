use std::path::{Path, PathBuf};

use acacia_dylib::{DylibError, FunctionRegistry};
use acacia_project::{
    manifest::ProjectManifest,
    native_plugins::{prepare_host_importer_artifacts, NativePluginError},
};

use crate::{ImporterCatalogError, ImporterRegistry};

pub use acacia_project::native_plugins::HostPluginRole;

#[derive(Debug, thiserror::Error)]
pub enum ProjectImporterCatalogError {
    #[error(transparent)]
    NativePlugin(#[from] NativePluginError),

    #[error("project engine identity is invalid: {0}")]
    InvalidEngineIdentity(ImporterCatalogError),

    #[error("failed to load importer plugin '{plugin}' from {path}: {source}")]
    LoadPlugin {
        plugin: String,
        path: PathBuf,
        source: Box<DylibError>,
    },

    #[error(
        "native plugin '{plugin}' is marked as an importer but does not export _acacia_importers"
    )]
    MissingCapability { plugin: String },

    #[error("failed to register native importer '{importer}' from plugin '{plugin}': {source}")]
    RegisterImporter {
        plugin: String,
        importer: String,
        source: ImporterCatalogError,
    },
}

pub fn project_importer_registry<F>(
    project_dir: &Path,
    manifest: &ProjectManifest,
    role: HostPluginRole,
    is_package_enabled: F,
) -> Result<ImporterRegistry, ProjectImporterCatalogError>
where
    F: Fn(&str) -> bool,
{
    let engine_identity = manifest.engine.version.clone();
    let mut registry = ImporterRegistry::with_package_filter(&engine_identity, is_package_enabled)
        .map_err(ProjectImporterCatalogError::InvalidEngineIdentity)?;
    let artifacts = prepare_host_importer_artifacts(project_dir, manifest, role)?;
    let mut libraries = FunctionRegistry::new();

    for artifact in artifacts {
        let library = libraries
            .load_verified(&artifact.path, &artifact.library_sha256)
            .map_err(|source| ProjectImporterCatalogError::LoadPlugin {
                plugin: artifact.key.clone(),
                path: artifact.path.clone(),
                source: Box::new(source),
            })?;
        let importers = library
            .native_importers(&engine_identity, &artifact.package_name)
            .map_err(|source| ProjectImporterCatalogError::LoadPlugin {
                plugin: artifact.key.clone(),
                path: artifact.path.clone(),
                source: Box::new(source),
            })?
            .ok_or_else(|| ProjectImporterCatalogError::MissingCapability {
                plugin: artifact.key.clone(),
            })?;

        for importer in importers {
            let importer_id = importer.catalog_entry().metadata().id.clone();
            let implementation = importer.implementation().clone();
            registry
                .register(importer, implementation)
                .map_err(|source| ProjectImporterCatalogError::RegisterImporter {
                    plugin: artifact.key.clone(),
                    importer: importer_id,
                    source,
                })?;
        }
    }

    Ok(registry)
}

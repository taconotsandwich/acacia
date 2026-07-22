use std::path::{Path, PathBuf};

use acacia_asset::PlatformProfile;
use acacia_dylib::{DylibError, FunctionRegistry};
use acacia_project::{
    manifest::ProjectManifest,
    native_plugins::{prepare_host_importer_artifacts, NativePluginError},
};

use crate::{ImporterRegistrationError, ImporterRegistry, NativeImporterAdapter};

pub use acacia_project::native_plugins::HostPluginRole;

#[derive(Debug, thiserror::Error)]
pub enum ProjectImporterCatalogError {
    #[error(transparent)]
    NativePlugin(#[from] NativePluginError),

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
        source: ImporterRegistrationError,
    },
}

pub fn project_importer_registry<F>(
    project_dir: &Path,
    manifest: &ProjectManifest,
    profile: PlatformProfile,
    role: HostPluginRole,
    is_package_enabled: F,
) -> Result<ImporterRegistry, ProjectImporterCatalogError>
where
    F: Fn(&str) -> bool,
{
    let mut registry = ImporterRegistry::with_profile_and_filter(profile, is_package_enabled);
    let artifacts = prepare_host_importer_artifacts(project_dir, manifest, role)?;
    let mut libraries = FunctionRegistry::new();

    for artifact in artifacts {
        let library = libraries.load_shared(&artifact.path).map_err(|source| {
            ProjectImporterCatalogError::LoadPlugin {
                plugin: artifact.key.clone(),
                path: artifact.path.clone(),
                source: Box::new(source),
            }
        })?;
        let importers = library
            .native_importers()
            .map_err(|source| ProjectImporterCatalogError::LoadPlugin {
                plugin: artifact.key.clone(),
                path: artifact.path.clone(),
                source: Box::new(source),
            })?
            .ok_or_else(|| ProjectImporterCatalogError::MissingCapability {
                plugin: artifact.key.clone(),
            })?;

        for importer in importers {
            let importer_id = importer.id().to_owned();
            registry
                .register(NativeImporterAdapter::new(importer))
                .map_err(|source| ProjectImporterCatalogError::RegisterImporter {
                    plugin: artifact.key.clone(),
                    importer: importer_id,
                    source,
                })?;
        }
    }

    Ok(registry)
}

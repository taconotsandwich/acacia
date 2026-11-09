use std::path::PathBuf;

use acacia_asset::ImporterCatalogError;
use acacia_dylib::DylibError;

use crate::managed_importer::ManagedImporterLoadError;
use crate::worker::capabilities::WorkerEnginePackageCapabilityError;

#[derive(Debug, thiserror::Error)]
pub(in crate::worker) enum WorkerRuntimeInitializationError {
    #[error(transparent)]
    EnginePackageCapability(#[from] WorkerEnginePackageCapabilityError),
    #[error("native importer artifact `{artifact_key}` path must be absolute: `{path}`")]
    RelativeArtifactPath { artifact_key: String, path: PathBuf },
    #[error(
        "failed to canonicalize native importer artifact `{artifact_key}` at `{path}`: {source}"
    )]
    ResolveArtifact {
        artifact_key: String,
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(
        "native importer artifact `{artifact_key}` path `{path}` is not its canonical path `{canonical}`"
    )]
    NonCanonicalArtifactPath {
        artifact_key: String,
        path: PathBuf,
        canonical: PathBuf,
    },
    #[error("failed to load native importer artifact `{artifact_key}` from `{path}`: {source}")]
    LoadPlugin {
        artifact_key: String,
        path: PathBuf,
        source: Box<DylibError>,
    },
    #[error(
        "native importer artifact `{artifact_key}` does not export the `_acacia_importers` capability"
    )]
    MissingCapability { artifact_key: String },
    #[error(
        "failed to register native importer `{importer_id}` from artifact `{artifact_key}`: {source}"
    )]
    RegisterImporter {
        artifact_key: String,
        importer_id: String,
        // Boxed for the same reason as `LoadPlugin`: this error travels as the
        // `Err` half of the runtime's initialization results.
        source: Box<ImporterCatalogError>,
    },
    #[error(transparent)]
    ManagedImporters(Box<ManagedImporterLoadError>),
    #[error("project script crate directories are invalid: {0}")]
    ScriptCrates(Box<ImporterCatalogError>),
    #[error("failed to register managed importer `{importer_id}` from `{assembly}`: {source}")]
    RegisterManagedImporter {
        assembly: PathBuf,
        importer_id: String,
        source: Box<ImporterCatalogError>,
    },
}

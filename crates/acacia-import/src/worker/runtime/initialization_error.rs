use std::path::PathBuf;

use acacia_asset::ImporterCatalogError;

use crate::managed_importer::ManagedImporterLoadError;
use crate::worker::capabilities::WorkerEnginePackageCapabilityError;

#[derive(Debug, thiserror::Error)]
pub(in crate::worker) enum WorkerRuntimeInitializationError {
    #[error(transparent)]
    EnginePackageCapability(#[from] WorkerEnginePackageCapabilityError),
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

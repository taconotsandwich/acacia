use acacia_asset::{AssetKey, ImportRole, ImporterImplementation};

use crate::{Sha256Digest, WorkerInitialization, WorkerReady};

impl WorkerReady {
    pub fn validate_catalog_provenance(
        &self,
        initialization: &WorkerInitialization,
    ) -> Result<(), WorkerCatalogProvenanceError> {
        if self.catalog().script_crates() != initialization.script_crates() {
            return Err(WorkerCatalogProvenanceError::ScriptCrates {
                expected: initialization.script_crates().to_vec(),
                actual: self.catalog().script_crates().to_vec(),
            });
        }
        for entry in self.catalog().importers() {
            let importer_id = &entry.metadata().id;
            if entry.engine_identity() != initialization.engine_identity() {
                return Err(WorkerCatalogProvenanceError::EngineIdentity {
                    importer_id: importer_id.clone(),
                    expected: initialization.engine_identity().to_string(),
                    actual: entry.engine_identity().to_string(),
                });
            }
            match entry.implementation() {
                ImporterImplementation::BuiltIn => {
                    let package = &entry.metadata().package;
                    if initialization
                        .engine_packages()
                        .binary_search(package)
                        .is_err()
                        && !(initialization.target().role() == ImportRole::Editor
                            && package == "acacia-ui"
                            && entry.editor_only_extensions() == entry.metadata().extensions)
                    {
                        return Err(WorkerCatalogProvenanceError::UndeclaredEnginePackage {
                            importer_id: importer_id.clone(),
                            package: package.clone(),
                        });
                    }
                }
                ImporterImplementation::Native { library_sha256 } => {
                    let package = &entry.metadata().package;
                    let declared = initialization.native_importers().iter().any(|artifact| {
                        artifact.package() == package && artifact.sha256() == library_sha256
                    });
                    if !declared {
                        return Err(WorkerCatalogProvenanceError::UndeclaredNativeArtifact {
                            importer_id: importer_id.clone(),
                            package: package.clone(),
                            library_sha256: library_sha256.clone(),
                        });
                    }
                }
                ImporterImplementation::Managed { assembly_sha256 } => {
                    let declared = initialization.managed_importers().is_some_and(|runtime| {
                        runtime
                            .assemblies()
                            .iter()
                            .any(|assembly| assembly.sha256() == assembly_sha256)
                    });
                    if !declared {
                        return Err(WorkerCatalogProvenanceError::UndeclaredManagedAssembly {
                            importer_id: importer_id.clone(),
                            assembly_sha256: assembly_sha256.clone(),
                        });
                    }
                }
            }
        }

        for artifact in initialization.native_importers() {
            let represented = self.catalog().importers().iter().any(|entry| {
                entry.metadata().package == artifact.package()
                    && matches!(
                        entry.implementation(),
                        ImporterImplementation::Native { library_sha256 }
                            if library_sha256 == artifact.sha256()
                    )
            });
            if !represented {
                return Err(WorkerCatalogProvenanceError::MissingNativeArtifact {
                    artifact_key: artifact.artifact_key().to_string(),
                    package: artifact.package().to_string(),
                    library_sha256: artifact.sha256().clone(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/editor_folder_provenance.rs"]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkerCatalogProvenanceError {
    #[error(
        "worker importer `{importer_id}` uses engine identity `{actual}` instead of `{expected}`"
    )]
    EngineIdentity {
        importer_id: String,
        expected: String,
        actual: String,
    },
    #[error(
        "worker built-in importer `{importer_id}` belongs to undeclared engine package `{package}`"
    )]
    UndeclaredEnginePackage {
        importer_id: String,
        package: String,
    },
    #[error(
        "worker native importer `{importer_id}` has undeclared artifact provenance `{package}` at {library_sha256}"
    )]
    UndeclaredNativeArtifact {
        importer_id: String,
        package: String,
        library_sha256: Sha256Digest,
    },
    #[error(
        "worker managed importer `{importer_id}` comes from undeclared assembly {assembly_sha256}"
    )]
    UndeclaredManagedAssembly {
        importer_id: String,
        assembly_sha256: Sha256Digest,
    },
    #[error(
        "worker ready catalog does not represent native artifact `{artifact_key}` from `{package}` at {library_sha256}"
    )]
    MissingNativeArtifact {
        artifact_key: String,
        package: String,
        library_sha256: Sha256Digest,
    },
    #[error("worker ready catalog keeps out script crates {actual:?} instead of {expected:?}")]
    ScriptCrates {
        expected: Vec<AssetKey>,
        actual: Vec<AssetKey>,
    },
}

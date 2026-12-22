use std::{io, path::PathBuf};

use acacia_dev_support::{
    EnvVarError, WorkspaceMetadataError, WorkspaceRootError, workspace_artifacts::WorkspaceArtifactError,
};

use crate::{
    cargo_hack::matrix::CargoHackMatrixError, cargo_inventory::CargoInventoryError,
    cargo_selection::CargoSelectionError, engine_profile::EngineProfileError, gpu_sources::GpuSourcesError,
    platform_cfgs::PlatformCfgsError, source_modules::SourceModulesError, step_catalog::StepCatalogError,
};

use super::{USAGE, breadth::BreadthPolicyError};

/// Failure while generating, validating, or printing verifier rows.
#[derive(Debug, thiserror::Error)]
pub enum RowsError {
    #[error("{USAGE}")]
    Usage,
    #[error("{0}")]
    WorkspaceRoot(#[from] WorkspaceRootError),
    #[error("{0}")]
    Inventory(#[from] CargoInventoryError),
    #[error("{0}")]
    EngineProfile(#[source] Box<EngineProfileError>),
    #[error("{0}")]
    WorkspacePath(#[from] WorkspaceArtifactError),
    #[error("{key} path is not UTF-8: {}", path.display())]
    NonUtf8EnvPath { key: &'static str, path: PathBuf },
    #[error("serialize step `{step_id}`: {source}")]
    SerializeStep {
        step_id: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error("{0}")]
    EnvVar(#[from] EnvVarError),
    #[error("{0}")]
    Matrix(#[from] CargoHackMatrixError),
    #[error("{0}")]
    Catalog(#[source] Box<StepCatalogError>),
    #[error("{0}")]
    SourceModules(#[from] SourceModulesError),
    #[error("{0}")]
    PlatformCfgs(#[from] PlatformCfgsError),
    #[error("{0}")]
    WorkspaceMetadata(#[from] WorkspaceMetadataError),
    #[error("{0}")]
    Selection(#[from] CargoSelectionError),
    #[error("{0}")]
    GpuSources(#[from] GpuSourcesError),
    #[error("read breadth policy {}: {source}", path.display())]
    ReadBreadthPolicy {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("breadth policy for `{package}`: {source}")]
    BreadthPolicySelection {
        package: String,
        #[source]
        source: CargoSelectionError,
    },
    #[error("{label} has a noncanonical package `{package}`")]
    NoncanonicalPackage { label: &'static str, package: String },
    #[error("{label} must be strictly sorted and unique at `{package}`")]
    UnsortedOrDuplicatePackage { label: &'static str, package: String },
    #[error("package exclusion `{package}` requires a canonical subject-specific rationale")]
    InvalidExclusionRationale { package: String },
    #[error(
        "workspace package coverage must claim each package once; \
         the named-step coverage list and the package exclusion ledger both claim {shared:?}"
    )]
    OverlappingCoverageClaims { shared: Vec<String> },
    #[error("workspace package coverage claims packages absent from live Cargo metadata: {stale:?}")]
    StaleCoverageClaims { stale: Vec<String> },
    #[error("{0}")]
    BreadthPolicy(#[from] BreadthPolicyError),
}

impl From<EngineProfileError> for RowsError {
    fn from(error: EngineProfileError) -> Self {
        Self::EngineProfile(Box::new(error))
    }
}

impl From<StepCatalogError> for RowsError {
    fn from(error: StepCatalogError) -> Self {
        Self::Catalog(Box::new(error))
    }
}

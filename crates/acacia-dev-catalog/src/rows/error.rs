use std::{fmt, io, path::PathBuf};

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
#[derive(Debug)]
pub enum RowsError {
    Usage,
    WorkspaceRoot(WorkspaceRootError),
    Inventory(CargoInventoryError),
    EngineProfile(Box<EngineProfileError>),
    WorkspacePath(WorkspaceArtifactError),
    NonUtf8EnvPath {
        key: &'static str,
        path: PathBuf,
    },
    SerializeStep {
        step_id: &'static str,
        source: serde_json::Error,
    },
    EnvVar(EnvVarError),
    Matrix(CargoHackMatrixError),
    Catalog(Box<StepCatalogError>),
    SourceModules(SourceModulesError),
    PlatformCfgs(PlatformCfgsError),
    WorkspaceMetadata(WorkspaceMetadataError),
    Selection(CargoSelectionError),
    GpuSources(GpuSourcesError),
    ReadBreadthPolicy {
        path: PathBuf,
        source: io::Error,
    },
    BreadthPolicySelection {
        package: String,
        source: CargoSelectionError,
    },
    NoncanonicalPackage {
        label: &'static str,
        package: String,
    },
    UnsortedOrDuplicatePackage {
        label: &'static str,
        package: String,
    },
    InvalidExclusionRationale {
        package: String,
    },
    OverlappingCoverageClaims {
        shared: Vec<String>,
    },
    StaleCoverageClaims {
        stale: Vec<String>,
    },
    BreadthPolicy(BreadthPolicyError),
}

impl fmt::Display for RowsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => f.write_str(USAGE),
            Self::WorkspaceRoot(error) => error.fmt(f),
            Self::Inventory(error) => error.fmt(f),
            Self::EngineProfile(error) => error.fmt(f),
            Self::WorkspacePath(error) => error.fmt(f),
            Self::NonUtf8EnvPath { key, path } => write!(f, "{key} path is not UTF-8: {}", path.display()),
            Self::SerializeStep { step_id, source } => write!(f, "serialize step `{step_id}`: {source}"),
            Self::EnvVar(error) => error.fmt(f),
            Self::Matrix(error) => error.fmt(f),
            Self::Catalog(error) => error.fmt(f),
            Self::SourceModules(error) => error.fmt(f),
            Self::PlatformCfgs(error) => error.fmt(f),
            Self::WorkspaceMetadata(error) => error.fmt(f),
            Self::Selection(error) => error.fmt(f),
            Self::GpuSources(error) => error.fmt(f),
            Self::ReadBreadthPolicy { path, source } => {
                write!(f, "read breadth policy {}: {source}", path.display())
            }
            Self::BreadthPolicySelection { package, source } => {
                write!(f, "breadth policy for `{package}`: {source}")
            }
            Self::NoncanonicalPackage { label, package } => {
                write!(f, "{label} has a noncanonical package `{package}`")
            }
            Self::UnsortedOrDuplicatePackage { label, package } => {
                write!(f, "{label} must be strictly sorted and unique at `{package}`")
            }
            Self::InvalidExclusionRationale { package } => {
                write!(
                    f,
                    "package exclusion `{package}` requires a canonical subject-specific rationale"
                )
            }
            Self::OverlappingCoverageClaims { shared } => write!(
                f,
                "workspace package coverage must claim each package once; \
                 the named-step coverage list and the package exclusion ledger both claim {shared:?}"
            ),
            Self::StaleCoverageClaims { stale } => write!(
                f,
                "workspace package coverage claims packages absent from live Cargo metadata: {stale:?}"
            ),
            Self::BreadthPolicy(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RowsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WorkspaceRoot(error) => Some(error),
            Self::Inventory(error) => Some(error),
            Self::EngineProfile(error) => Some(error.as_ref()),
            Self::WorkspacePath(error) => Some(error),
            Self::SerializeStep { source, .. } => Some(source),
            Self::EnvVar(error) => Some(error),
            Self::Matrix(error) => Some(error),
            Self::Catalog(error) => Some(error.as_ref()),
            Self::SourceModules(error) => Some(error),
            Self::PlatformCfgs(error) => Some(error),
            Self::WorkspaceMetadata(error) => Some(error),
            Self::Selection(error) | Self::BreadthPolicySelection { source: error, .. } => Some(error),
            Self::GpuSources(error) => Some(error),
            Self::ReadBreadthPolicy { source, .. } => Some(source),
            Self::BreadthPolicy(error) => Some(error),
            Self::Usage
            | Self::NonUtf8EnvPath { .. }
            | Self::NoncanonicalPackage { .. }
            | Self::UnsortedOrDuplicatePackage { .. }
            | Self::InvalidExclusionRationale { .. }
            | Self::OverlappingCoverageClaims { .. }
            | Self::StaleCoverageClaims { .. } => None,
        }
    }
}

impl From<WorkspaceRootError> for RowsError {
    fn from(error: WorkspaceRootError) -> Self {
        Self::WorkspaceRoot(error)
    }
}

impl From<CargoInventoryError> for RowsError {
    fn from(error: CargoInventoryError) -> Self {
        Self::Inventory(error)
    }
}

impl From<EngineProfileError> for RowsError {
    fn from(error: EngineProfileError) -> Self {
        Self::EngineProfile(Box::new(error))
    }
}

impl From<WorkspaceArtifactError> for RowsError {
    fn from(error: WorkspaceArtifactError) -> Self {
        Self::WorkspacePath(error)
    }
}

impl From<EnvVarError> for RowsError {
    fn from(error: EnvVarError) -> Self {
        Self::EnvVar(error)
    }
}

impl From<CargoHackMatrixError> for RowsError {
    fn from(error: CargoHackMatrixError) -> Self {
        Self::Matrix(error)
    }
}

impl From<StepCatalogError> for RowsError {
    fn from(error: StepCatalogError) -> Self {
        Self::Catalog(Box::new(error))
    }
}

impl From<SourceModulesError> for RowsError {
    fn from(error: SourceModulesError) -> Self {
        Self::SourceModules(error)
    }
}

impl From<PlatformCfgsError> for RowsError {
    fn from(error: PlatformCfgsError) -> Self {
        Self::PlatformCfgs(error)
    }
}

impl From<WorkspaceMetadataError> for RowsError {
    fn from(error: WorkspaceMetadataError) -> Self {
        Self::WorkspaceMetadata(error)
    }
}

impl From<CargoSelectionError> for RowsError {
    fn from(error: CargoSelectionError) -> Self {
        Self::Selection(error)
    }
}

impl From<GpuSourcesError> for RowsError {
    fn from(error: GpuSourcesError) -> Self {
        Self::GpuSources(error)
    }
}

impl From<BreadthPolicyError> for RowsError {
    fn from(error: BreadthPolicyError) -> Self {
        Self::BreadthPolicy(error)
    }
}

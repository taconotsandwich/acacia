use std::{io, path::PathBuf};

use acacia_dev_support::WorkspaceRootError;
use acacia_engine_packages::{
    EditorBuildPlanError, EditorBuildProfileError, EnginePackageError, managed_sources::ManagedSourceError,
};

use super::ACACIA_ENGINE_PROFILE;

/// Failure while parsing, resolving, or printing an engine profile.
#[derive(Debug, thiserror::Error)]
pub enum EngineProfileError {
    #[error("{ACACIA_ENGINE_PROFILE} contains an empty package id")]
    EmptyPackageId,
    #[error("{ACACIA_ENGINE_PROFILE}: unknown engine package `{id}`")]
    UnknownPackage { id: String },
    #[error("{ACACIA_ENGINE_PROFILE}: duplicate engine package `{id}`")]
    DuplicatePackage { id: String },
    #[error("{ACACIA_ENGINE_PROFILE} must list at least one package")]
    EmptyProfile,
    #[error("{ACACIA_ENGINE_PROFILE}: {0}")]
    ResolveEnvPackages(#[source] EnginePackageError),
    #[error("read {ACACIA_ENGINE_PROFILE}: {0}")]
    ReadEnv(#[source] std::env::VarError),
    #[error("{0}")]
    ResolveBuildPlan(#[from] EditorBuildPlanError),
    #[error("{0}")]
    ResolveBundledProfile(#[from] EditorBuildProfileError),
    #[error("{0}")]
    WorkspaceRoot(#[from] WorkspaceRootError),
    #[error("{0}")]
    ManagedSources(#[source] ManagedSourceError),
    #[error("read {}: {source}", path.display())]
    ReadDotnetSource {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("serialize engine profile: {0}")]
    SerializePlan(#[source] serde_json::Error),
}

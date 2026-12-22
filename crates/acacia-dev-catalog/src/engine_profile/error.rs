use std::{fmt, io, path::PathBuf};

use acacia_dev_support::WorkspaceRootError;
use acacia_engine_packages::{
    EditorBuildPlanError, EditorBuildProfileError, EnginePackageError, managed_sources::ManagedSourceError,
};

use super::ACACIA_ENGINE_PROFILE;

/// Failure while parsing, resolving, or printing an engine profile.
#[derive(Debug)]
pub enum EngineProfileError {
    EmptyPackageId,
    UnknownPackage { id: String },
    DuplicatePackage { id: String },
    EmptyProfile,
    ResolveEnvPackages(EnginePackageError),
    ReadEnv(std::env::VarError),
    ResolveBuildPlan(EditorBuildPlanError),
    ResolveBundledProfile(EditorBuildProfileError),
    WorkspaceRoot(WorkspaceRootError),
    ManagedSources(ManagedSourceError),
    ReadDotnetSource { path: PathBuf, source: io::Error },
    SerializePlan(serde_json::Error),
}

impl fmt::Display for EngineProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPackageId => write!(f, "{ACACIA_ENGINE_PROFILE} contains an empty package id"),
            Self::UnknownPackage { id } => write!(f, "{ACACIA_ENGINE_PROFILE}: unknown engine package `{id}`"),
            Self::DuplicatePackage { id } => write!(f, "{ACACIA_ENGINE_PROFILE}: duplicate engine package `{id}`"),
            Self::EmptyProfile => write!(f, "{ACACIA_ENGINE_PROFILE} must list at least one package"),
            Self::ResolveEnvPackages(error) => write!(f, "{ACACIA_ENGINE_PROFILE}: {error}"),
            Self::ReadEnv(error) => write!(f, "read {ACACIA_ENGINE_PROFILE}: {error}"),
            Self::ResolveBuildPlan(error) => error.fmt(f),
            Self::ResolveBundledProfile(error) => error.fmt(f),
            Self::WorkspaceRoot(error) => error.fmt(f),
            Self::ManagedSources(error) => error.fmt(f),
            Self::ReadDotnetSource { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::SerializePlan(error) => write!(f, "serialize engine profile: {error}"),
        }
    }
}

impl std::error::Error for EngineProfileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ResolveEnvPackages(error) => Some(error),
            Self::ReadEnv(error) => Some(error),
            Self::ResolveBuildPlan(error) => Some(error),
            Self::ResolveBundledProfile(error) => Some(error),
            Self::WorkspaceRoot(error) => Some(error),
            Self::ManagedSources(error) => Some(error),
            Self::ReadDotnetSource { source, .. } => Some(source),
            Self::SerializePlan(error) => Some(error),
            Self::EmptyPackageId | Self::UnknownPackage { .. } | Self::DuplicatePackage { .. } | Self::EmptyProfile => {
                None
            }
        }
    }
}

impl From<EditorBuildPlanError> for EngineProfileError {
    fn from(error: EditorBuildPlanError) -> Self {
        Self::ResolveBuildPlan(error)
    }
}

impl From<EditorBuildProfileError> for EngineProfileError {
    fn from(error: EditorBuildProfileError) -> Self {
        Self::ResolveBundledProfile(error)
    }
}

impl From<WorkspaceRootError> for EngineProfileError {
    fn from(error: WorkspaceRootError) -> Self {
        Self::WorkspaceRoot(error)
    }
}

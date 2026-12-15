use std::{fmt, io, path::PathBuf, process::ExitStatus};

use acacia_dev_support::{WorkspaceMetadataError, WorkspaceRootError};
use acacia_engine_packages::{
    EditorBuildPlanError, EditorBuildProfileError, EnginePackageError, managed_sources::ManagedSourceError,
};

use crate::covering::{CoveringError, managed::ManagedProjectError};

use super::ACACIA_ENGINE_PROFILE;

/// Failure while parsing, resolving, deriving, or printing an engine profile.
#[derive(Debug)]
pub enum EngineProfileError {
    EmptyPackageId,
    UnknownPackage {
        id: String,
    },
    DuplicatePackage {
        id: String,
    },
    EmptyProfile,
    ResolveEnvPackages(EnginePackageError),
    ReadEnv(std::env::VarError),
    ResolveBuildPlan(EditorBuildPlanError),
    ResolveBundledProfile(EditorBuildProfileError),
    ResolvePackages(EnginePackageError),
    Covering(Box<CoveringError>),
    ManagedProjects(ManagedProjectError),
    ManagedSources(ManagedSourceError),
    GitRefNotFound {
        reference: String,
        root: PathBuf,
    },
    GitSpawn {
        args: String,
        source: io::Error,
    },
    GitNonZeroExit {
        args: String,
        status: ExitStatus,
        stderr: String,
    },
    NonUtf8GitPath(std::str::Utf8Error),
    WorkspaceRoot(WorkspaceRootError),
    ParseCoveringPaths(serde_json::Error),
    WorkspaceMetadata(WorkspaceMetadataError),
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
            Self::ResolvePackages(error) => error.fmt(f),
            Self::Covering(error) => error.fmt(f),
            Self::ManagedProjects(error) => error.fmt(f),
            Self::ManagedSources(error) => error.fmt(f),
            Self::GitRefNotFound { reference, root } => {
                write!(f, "git ref `{reference}` was not found in {}", root.display())
            }
            Self::GitSpawn { args, source } => write!(f, "git {args}: {source}"),
            Self::GitNonZeroExit { args, status, stderr } => {
                write!(f, "git {args} failed with {status}: {stderr}")
            }
            Self::NonUtf8GitPath(error) => write!(f, "git changed path is not UTF-8: {error}"),
            Self::WorkspaceRoot(error) => error.fmt(f),
            Self::ParseCoveringPaths(error) => {
                write!(f, "engine-profile covering paths must be a JSON array: {error}")
            }
            Self::WorkspaceMetadata(error) => error.fmt(f),
            Self::SerializePlan(error) => write!(f, "serialize engine profile: {error}"),
        }
    }
}

impl std::error::Error for EngineProfileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ResolveEnvPackages(error) | Self::ResolvePackages(error) => Some(error),
            Self::ReadEnv(error) => Some(error),
            Self::ResolveBuildPlan(error) => Some(error),
            Self::ResolveBundledProfile(error) => Some(error),
            Self::Covering(error) => Some(error.as_ref()),
            Self::ManagedProjects(error) => Some(error),
            Self::ManagedSources(error) => Some(error),
            Self::GitSpawn { source, .. } => Some(source),
            Self::NonUtf8GitPath(error) => Some(error),
            Self::WorkspaceRoot(error) => Some(error),
            Self::ParseCoveringPaths(error) | Self::SerializePlan(error) => Some(error),
            Self::WorkspaceMetadata(error) => Some(error),
            Self::EmptyPackageId
            | Self::UnknownPackage { .. }
            | Self::DuplicatePackage { .. }
            | Self::EmptyProfile
            | Self::GitRefNotFound { .. }
            | Self::GitNonZeroExit { .. } => None,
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

impl From<CoveringError> for EngineProfileError {
    fn from(error: CoveringError) -> Self {
        Self::Covering(Box::new(error))
    }
}

impl From<ManagedProjectError> for EngineProfileError {
    fn from(error: ManagedProjectError) -> Self {
        Self::ManagedProjects(error)
    }
}

impl From<ManagedSourceError> for EngineProfileError {
    fn from(error: ManagedSourceError) -> Self {
        Self::ManagedSources(error)
    }
}

impl From<WorkspaceRootError> for EngineProfileError {
    fn from(error: WorkspaceRootError) -> Self {
        Self::WorkspaceRoot(error)
    }
}

impl From<WorkspaceMetadataError> for EngineProfileError {
    fn from(error: WorkspaceMetadataError) -> Self {
        Self::WorkspaceMetadata(error)
    }
}

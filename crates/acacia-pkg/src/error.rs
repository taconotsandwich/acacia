use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum PkgError {
    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),

    #[error(transparent)]
    Paths(#[from] acacia_paths::AcaciaPathError),

    #[error("failed to parse package manifest at {path}: {reason}")]
    ManifestParseError { path: PathBuf, reason: String },

    #[error("invalid package manifest at {path}: {reason}")]
    InvalidManifest { path: PathBuf, reason: String },

    #[error("invalid C# script export `{pattern}`: {reason}")]
    InvalidScriptExport { pattern: String, reason: String },

    #[error("failed to parse lockfile: {0}")]
    LockfileParseError(String),

    #[error("invalid lockfile entry `{name}`: {source}")]
    InvalidLockfileEntry {
        name: String,
        #[source]
        source: crate::lockfile::LockfileEntryError,
    },

    #[error(
        "version conflict for package `{name}`:\n  {requirer_a} requires: {range_a}\n  {requirer_b} requires: {range_b}\n  no version satisfies both constraints"
    )]
    VersionConflict {
        name: String,
        requirer_a: String,
        range_a: String,
        requirer_b: String,
        range_b: String,
    },

    #[error("circular dependency detected: {}", path.join(" -> "))]
    CircularDependency { path: Vec<String> },

    #[error("package `{name}` requires engine {constraint}, but project uses {project_version}")]
    IncompatibleEngine {
        name: String,
        constraint: String,
        project_version: String,
    },

    #[error("package `{0}` not found")]
    PackageNotFound(String),

    #[error("cannot remove `{name}`: required by {dependent}")]
    DependencyRequired { name: String, dependent: String },

    #[error("not a package: {0} (missing package.toml)")]
    NotAPackage(PathBuf),

    #[error("commit {commit} not found for package `{name}`")]
    CommitNotFound { name: String, commit: String },

    #[error("invalid package name `{name}`: {source}")]
    InvalidPackageName {
        name: String,
        #[source]
        source: crate::manifest::PackageNameError,
    },

    #[error("commit `{commit}` of package `{name}` is not a full SHA of 40 or 64 hex digits")]
    InvalidCommit { name: String, commit: String },

    #[error("directory {} already exists", path.display())]
    DirectoryExists { path: PathBuf },

    #[error(transparent)]
    IO(#[from] std::io::Error),
}

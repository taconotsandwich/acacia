#![forbid(unsafe_code)]

use acacia_editor_protocol::editor_lock::OpenEditor;
use acacia_engine_packages::EditorPackageBuildManifestParseError;
use acacia_project::manifest::ManifestError;
use acacia_project::scaffold::ProjectError;

#[derive(Debug, thiserror::Error)]
pub enum LauncherError {
    #[error("no project selected")]
    NoProjectSelected,
    #[error("no project is listed at {0}")]
    ProjectNotListed(String),
    #[error("this removal action is unavailable for the project")]
    ProjectRemovalUnavailable,

    #[error("user home directory is unavailable")]
    MissingUserHome,

    #[error(transparent)]
    Paths(#[from] acacia_paths::AcaciaPathError),

    #[error("project root must not be empty")]
    EmptyProjectRoot,

    #[error("package root must not be empty")]
    EmptyPackageRoot,

    #[error(transparent)]
    InvalidProjectName(#[from] acacia_project::manifest::InvalidProjectName),

    #[error("'{0}' is not a project folder's path")]
    InvalidProjectPath(String),

    #[error("project already exists at {0}")]
    ProjectAlreadyExists(String),

    #[error("'{0}' is not a package folder's path")]
    InvalidPackagePath(String),

    #[error("failed to create package: {0}")]
    PackageCreate(#[from] acacia_pkg::error::PkgError),

    #[error("project does not exist at {0}")]
    ProjectNotFound(String),

    #[error("project at {path} is already open in {editor}")]
    ProjectInUse { path: String, editor: OpenEditor },

    #[error("editor executable was not found next to this program: {0}")]
    EditorNotFound(String),

    #[error("could not tell whether an editor has the project at {path} open: {source}")]
    EditorLock { path: String, source: std::io::Error },

    #[error("could not use the editor startup directory {path}: {source}")]
    StartupDir { path: String, source: std::io::Error },

    #[error("could not open the editor log {path}: {source}")]
    LaunchLog { path: String, source: std::io::Error },

    #[error("could not start the editor {path}: {source}")]
    EditorSpawn { path: String, source: std::io::Error },

    #[error("socket {0} already exists; select it explicitly or choose a new path")]
    SocketExists(String),

    #[error("the editor exited with {status} before it was ready: {output}\nThe full log is {log}")]
    EditorExited {
        status: String,
        /// The last lines it wrote to its log.
        output: String,
        log: String,
    },

    #[error("the editor could not open the project: {0}")]
    ProjectNotOpened(String),

    #[error("the start of the editor was cancelled")]
    StartCancelled,

    #[error("the editor was started, but its start cannot be followed: {0}")]
    StartNotFollowed(String),

    #[error("failed to read editor package manifest {path}: {source}")]
    EditorPackageManifestRead { path: String, source: std::io::Error },

    #[error("failed to parse editor package manifest {path}: {source}")]
    EditorPackageManifestParse {
        path: String,
        source: EditorPackageBuildManifestParseError,
    },

    #[error("project requires packages unsupported by this editor build ({mode}): {missing}")]
    UnsupportedEditorPackages { mode: String, missing: String },

    #[error("failed to read/write launcher config: {0}")]
    ConfigIO(#[from] std::io::Error),

    #[error("failed to parse launcher config: {0}")]
    ConfigDeserialize(#[from] toml::de::Error),

    #[error("failed to serialize launcher config: {0}")]
    ConfigSerialize(#[from] toml::ser::Error),

    #[error("failed to create project: {0}")]
    ProjectCreate(#[source] Box<ProjectError>),

    #[error("failed to load project manifest: {0}")]
    Manifest(#[from] ManifestError),

    #[error("{0}")]
    EnginePackages(#[from] acacia_engine_packages::EnginePackageError),

    #[error("failed to move project to OS Trash: {0}")]
    TrashFailed(String),

    #[error("failed to reveal project: {0}")]
    RevealFailed(#[source] opener::OpenError),
}

impl From<ProjectError> for LauncherError {
    fn from(error: ProjectError) -> Self {
        Self::ProjectCreate(Box::new(error))
    }
}

pub mod config;
pub mod instance;
pub mod launch;
pub mod presentation;
pub mod project;
pub mod routes;
pub mod serve;
pub mod sessions;
pub mod store;
mod time;

#[cfg(test)]
#[path = "tests/support.rs"]
mod test_support;

use std::path::PathBuf;
use std::process::ExitStatus;

use crate::manifest::ManifestError;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[cfg(feature = "build")]
    #[error(transparent)]
    Build(Box<acacia_build::BuildError>),

    #[cfg(feature = "run")]
    #[error(transparent)]
    Run(Box<acacia_run::RunError>),

    #[cfg(feature = "editor")]
    #[error(transparent)]
    EditorCli(Box<acacia_editor_cli::EditorCliError>),

    #[cfg(feature = "acacia-agent")]
    #[error(transparent)]
    Mcp(#[from] acacia_editor_mcp::McpServerError),

    #[cfg(feature = "acacia-agent")]
    #[error("select a project with --project, or an editor with --socket")]
    McpTargetMissing,

    #[cfg(feature = "acacia-agent")]
    #[error("--tls-cert and --tls-key need --http")]
    McpTlsWithoutHttp,

    #[cfg(feature = "acacia-agent")]
    #[error("{variable} is '{value}', not an <address>:<port> for the HTTP transport: {source}")]
    McpHttpAddress {
        variable: &'static str,
        value: String,
        #[source]
        source: std::net::AddrParseError,
    },

    #[cfg(feature = "import")]
    #[error(transparent)]
    ImportCli(Box<acacia_import_cli::ImportCliError>),

    #[error(transparent)]
    Manifest(#[from] ManifestError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    IO(#[from] std::io::Error),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error(transparent)]
    TomlEdit(#[from] toml_edit::TomlError),

    #[error(transparent)]
    Project(Box<acacia_project::scaffold::ProjectError>),

    #[error(transparent)]
    Launcher(Box<acacia_launcher::LauncherError>),

    #[error(transparent)]
    Pkg(#[from] acacia_pkg::error::PkgError),

    #[cfg(feature = "build")]
    #[error(transparent)]
    Platform(#[from] acacia_build::PlatformError),

    #[cfg(feature = "build")]
    #[error(
        "default native target '{}' is {expected_arch}, but this host is {host_arch}; \
         pass --target explicitly to cross-build it",
        .target.package_token()
    )]
    UnsupportedHostArchitecture {
        target: acacia_build::TargetPlatform,
        expected_arch: &'static str,
        host_arch: &'static str,
    },

    #[error("--smoke-seconds is not available for dedicated server runs")]
    ServerSmokeUnsupported,

    #[error("a plan run takes no '{argument}'; each instance of the plan sets its own")]
    PlanRunArgument { argument: &'static str },

    #[cfg(feature = "lighting")]
    #[error("failed to read {}: {source}", .path.display())]
    LightingProfileRead {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[cfg(feature = "lighting")]
    #[error("{}: {source}", .path.display())]
    LightingProfileParse {
        path: PathBuf,
        #[source]
        source: Box<acacia_lightbake::LightingBakeProfileError>,
    },

    #[cfg(feature = "import")]
    #[error("an import takes at least one path or a source, not both, and a force only with paths")]
    ImportSelection,

    #[cfg(feature = "lighting")]
    #[error("a lighting bake needs the scene to bake")]
    LightingSceneRequired,

    #[cfg(feature = "lighting")]
    #[error(transparent)]
    LightingBake(Box<acacia_lightbake::SceneBakeError>),

    #[cfg(feature = "lighting")]
    #[error(transparent)]
    LightingBakeCancelled(#[from] acacia_lightbake::BakeCancelled),

    #[error("cancelled")]
    Cancelled,

    /// The router, or the process a run was sent to, does not take the run.
    #[error(transparent)]
    RouteRefused(#[from] acacia_scripting_tools::RouteError),

    #[error(transparent)]
    EditorClient(Box<acacia_editor_client::EditorClientError>),

    /// A route failed whose error only its message is left of: another process
    /// ran it, or its owner answers with a message.
    #[error("{message}")]
    RouteFailed { message: String },

    #[error("job '{job}' is done, and its result was too large to keep")]
    ResultLost { job: acacia_editor_protocol::jobs::JobId },

    #[error("the acacia command line serves no route '{api}'")]
    RouteNotServed { api: String },

    #[cfg(feature = "build")]
    #[error(transparent)]
    RouteArguments(#[from] acacia_editor_protocol::routes::RouteArgumentError),

    #[error("the arguments of a run take at most {} MiB", acacia_editor_protocol::agentic::MAX_MESSAGE_BYTES >> 20)]
    ArgumentsTooLarge,

    #[error("cannot read the arguments in {}: {source}", .path.display())]
    ArgumentsFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("cannot enter project '{}': {source}", .path.display())]
    ProjectFolder {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("this route needs a project")]
    ProjectRequired,

    #[error("the project has no running job '{job}' for a worker to do")]
    WorkerJobMissing { job: acacia_editor_protocol::jobs::JobId },

    #[error("cannot rewrite the engine packages of acacia.toml: {0}")]
    EnginePackagesManifest(String),

    #[cfg(feature = "build")]
    #[error("a clean takes either a build profile id, or any of a role, a target and a profile")]
    CleanSelection,

    #[cfg(feature = "build")]
    #[error("a build profile id ends in -dev or -release, with -server after it for the server")]
    CleanProfileId,

    #[cfg(all(feature = "build", not(feature = "run")))]
    #[error("this acacia was built without the players' run")]
    RunUnsupported,

    #[error("a check needs a project, or a path, a source, or a DLC catalog and its base")]
    CheckInput,

    #[cfg(not(feature = "build"))]
    #[error("this acacia was built without the DLC catalog check")]
    DlcCheckUnsupported,

    #[error("--watch needs files to watch, and stdin is not one")]
    WatchRequiresFiles,

    #[error("cannot handle Ctrl-C: {source}")]
    InterruptHandler {
        #[source]
        source: ctrlc::Error,
    },

    #[error("cannot watch files: {source}")]
    WatchFiles {
        #[source]
        source: acacia_fs::watch::notify::Error,
    },

    #[error(transparent)]
    WatchProcessSpawn(#[from] acacia_process_supervisor::ProcessSpawnError),

    #[error("{label}: {source}")]
    NodeParse {
        label: String,
        #[source]
        source: acacia_node::NodeError,
    },

    #[error("{}", .issues.join("\n"))]
    ValidationIssues { issues: Vec<String> },

    #[error("required development checks failed")]
    DoctorChecksFailed,

    #[error("merge conflict")]
    MergeConflict,

    #[error("cannot determine git URL")]
    MissingGitUrl,

    #[error("[packages] is not a table")]
    InvalidPackagesTable,

    #[error("directory '{}' already exists", .path.display())]
    DirectoryAlreadyExists { path: PathBuf },

    #[error("invalid {kind} '{name}': {source}")]
    InvalidPackageName {
        kind: &'static str,
        name: String,
        #[source]
        source: acacia_pkg::manifest::PackageNameError,
    },

    #[error("invalid {kind} '{value}': {source}")]
    InvalidVersion {
        kind: &'static str,
        value: String,
        #[source]
        source: semver::Error,
    },

    #[error("{command} failed: {source}")]
    GitSpawn {
        command: &'static str,
        #[source]
        source: std::io::Error,
    },

    #[error("{command} failed")]
    GitNonZeroExit { command: &'static str, status: ExitStatus },

    #[error("git tag {tag} failed (tag may already exist)")]
    GitTagNonZeroExit { tag: String, status: ExitStatus },

    #[error("dependency '{name}' must specify exactly one of `git`, `path`, or `registry`")]
    DependencySourceCount { name: String },

    #[error("dependency '{name}' must specify `git`, `path`, or `registry`")]
    DependencyMissingSource { name: String },

    #[error("dependency '{name}' has `registry = false`; omit `registry` or set it to true")]
    DependencyRegistryDisabled { name: String },

    #[error("registry dependency '{name}' requires a `version` field")]
    RegistryDependencyMissingVersion { name: String },

    #[error("registry dependency '{name}' has invalid `version`: {source}")]
    RegistryDependencyInvalidVersion {
        name: String,
        #[source]
        source: semver::Error,
    },

    #[error("git dependency '{name}' requires exactly one of `tag`, `branch`, or `rev`")]
    GitDependencySelectorCount { name: String },

    #[error("git dependency '{name}' requires `tag`, `branch`, or `rev`")]
    GitDependencyMissingSelector { name: String },

    #[error("dependency '{name}' {field} must not be empty")]
    DependencyEmptyField { name: String, field: &'static str },

    #[error("dependency '{name}' {owner} cannot include {field}")]
    DependencyForbiddenField {
        name: String,
        owner: &'static str,
        field: &'static str,
    },

    #[cfg(feature = "test")]
    #[error(transparent)]
    ProjectTest(Box<acacia_test::TestFailure>),

    #[error("watch the process this work is for: {source}")]
    ParentLifetimeWatchSpawn {
        #[source]
        source: std::io::Error,
    },

    #[cfg(feature = "test")]
    #[error("runner omitted the requested contract coverage report")]
    MissingContractCoverageReport,

    #[cfg(feature = "test")]
    #[error("project tests failed: {passed} of {total} passed (run {run_id})")]
    ProjectTestsFailed {
        passed: usize,
        total: usize,
        run_id: String,
    },
}

impl CliError {
    /// What the process exits with. A cancelled command ends as a shell reports
    /// one that Ctrl-C killed.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Cancelled => 130,
            _ => 1,
        }
    }
}

#[cfg(feature = "build")]
impl From<acacia_build::BuildError> for CliError {
    fn from(error: acacia_build::BuildError) -> Self {
        Self::Build(Box::new(error))
    }
}

#[cfg(feature = "run")]
impl From<acacia_run::RunError> for CliError {
    fn from(error: acacia_run::RunError) -> Self {
        Self::Run(Box::new(error))
    }
}

#[cfg(feature = "editor")]
impl From<acacia_editor_cli::EditorCliError> for CliError {
    fn from(error: acacia_editor_cli::EditorCliError) -> Self {
        Self::EditorCli(Box::new(error))
    }
}

#[cfg(feature = "import")]
impl From<acacia_import_cli::ImportCliError> for CliError {
    fn from(error: acacia_import_cli::ImportCliError) -> Self {
        Self::ImportCli(Box::new(error))
    }
}

impl From<acacia_project::scaffold::ProjectError> for CliError {
    fn from(error: acacia_project::scaffold::ProjectError) -> Self {
        Self::Project(Box::new(error))
    }
}

impl From<acacia_editor_client::EditorClientError> for CliError {
    fn from(error: acacia_editor_client::EditorClientError) -> Self {
        Self::EditorClient(Box::new(error))
    }
}

impl From<acacia_launcher::LauncherError> for CliError {
    fn from(error: acacia_launcher::LauncherError) -> Self {
        Self::Launcher(Box::new(error))
    }
}

#[cfg(feature = "lighting")]
impl From<acacia_lightbake::SceneBakeError> for CliError {
    fn from(error: acacia_lightbake::SceneBakeError) -> Self {
        Self::LightingBake(Box::new(error))
    }
}

#[cfg(feature = "test")]
impl From<acacia_test::TestFailure> for CliError {
    fn from(error: acacia_test::TestFailure) -> Self {
        Self::ProjectTest(Box::new(error))
    }
}

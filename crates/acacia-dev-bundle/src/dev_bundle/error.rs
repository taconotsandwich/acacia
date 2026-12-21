use std::{fmt, io, path::PathBuf, process::ExitStatus};

use acacia_build::BuildError;
use acacia_dev_support::{ParseArgsError, ToolRequirementError, WorkspaceRootError};
use acacia_engine_identity::capture::CaptureError;
use acacia_engine_packages::{EditorBuildPlanError, EditorBuildProfileError, EnginePackageError};
use acacia_paths::AcaciaPathError;
use acacia_project::native_plugins::engine_snapshot::EngineSnapshotError;
use acacia_scripting_build::{DotnetOutputError, DotnetSdkError};

use crate::install_error::InstallError;

use super::{native_libs::NativeLibsError, platform::HostPlatformError, process::format_exit_status};

/// Failure while parsing, building, staging, packaging, or installing an Acacia
/// bundle.
#[derive(Debug)]
pub enum BundleError {
    UnknownCommand {
        command: String,
    },
    HelpUnsupportedInLibrary,
    ParseOptions(ParseArgsError),
    UnexpectedSelector {
        selector: String,
    },
    EmptySelector,
    UnknownSelector {
        selector: String,
        profiles: Option<Vec<String>>,
        packages: Vec<&'static str>,
    },
    WorkspaceRoot(WorkspaceRootError),
    Platform(HostPlatformError),
    EngineIdentity(CaptureError),
    EngineSnapshot(EngineSnapshotError),
    ToolRequirement(ToolRequirementError),
    BuildPlan(EditorBuildPlanError),
    BuildProfile(EditorBuildProfileError),
    EnginePackages(EnginePackageError),
    DotnetSdk(Box<DotnetSdkError>),
    DotnetOutput(Box<DotnetOutputError>),
    EngineOutputRoot(AcaciaPathError),
    BuildApplication(Box<BuildError>),
    NativeLibs(NativeLibsError),
    Install(Box<InstallError>),
    CreateStageLockDir {
        path: PathBuf,
        source: io::Error,
    },
    InspectStageLock {
        path: PathBuf,
        source: io::Error,
    },
    InvalidStageLockFile {
        path: PathBuf,
    },
    OpenStageLock {
        path: PathBuf,
        source: io::Error,
    },
    AcquireStageLock {
        path: PathBuf,
        source: acacia_file_lock::TryLockError,
    },
    SerializeManifest {
        source: serde_json::Error,
    },
    IO {
        action: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    CopyPath {
        source_path: PathBuf,
        destination: PathBuf,
        source: io::Error,
    },
    SymlinkPath {
        link: PathBuf,
        target: PathBuf,
        source: io::Error,
    },
    MissingFileName {
        path: PathBuf,
    },
    Spawn {
        program: String,
        source: io::Error,
    },
    NonZeroExit {
        program: String,
        args: Vec<String>,
        status: ExitStatus,
    },
    DesktopHostRequired,
    MissingApplicationAsset {
        path: PathBuf,
    },
    MissingBinary {
        kind: &'static str,
        path: PathBuf,
    },
    MissingStagedBundle {
        kind: &'static str,
        path: PathBuf,
    },
    MissingAppName {
        path: PathBuf,
    },
    MissingHeadedAppFeatures {
        app: String,
        package: String,
        features: Vec<String>,
    },
    MacosOptionsRequirePackage,
    HeadlessMacosPackageUnsupported,
    MacosOptionsRequireMacosHost,
    NotarizeRequiresNonAdHocIdentity,
    SigningIdentityFailed {
        identity: String,
        source: Box<BundleError>,
    },
}

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand { command } => write!(f, "unknown bundle command '{command}'"),
            Self::HelpUnsupportedInLibrary => f.write_str("--help is only supported by the public build command"),
            Self::ParseOptions(error) => error.fmt(f),
            Self::UnexpectedSelector { selector } => {
                write!(f, "build accepts at most one selector; unexpected '{selector}'")
            }
            Self::EmptySelector => f.write_str("build selector must not be empty"),
            Self::UnknownSelector {
                selector,
                profiles,
                packages,
            } => {
                let profiles_text = match profiles {
                    Some(list) => list.join(", "),
                    None => "<unavailable>".to_string(),
                };
                write!(
                    f,
                    "unknown build selector '{selector}'; profiles: {profiles_text}; packages: {}",
                    packages.join(", ")
                )
            }
            Self::WorkspaceRoot(error) => error.fmt(f),
            Self::Platform(error) => error.fmt(f),
            Self::EngineIdentity(error) => error.fmt(f),
            Self::EngineSnapshot(error) => error.fmt(f),
            Self::ToolRequirement(error) => error.fmt(f),
            Self::BuildPlan(error) => error.fmt(f),
            Self::BuildProfile(error) => error.fmt(f),
            Self::EnginePackages(error) => error.fmt(f),
            Self::DotnetSdk(error) => write!(f, "prepare pinned .NET SDK: {error}"),
            Self::DotnetOutput(error) => error.fmt(f),
            Self::EngineOutputRoot(error) => error.fmt(f),
            Self::BuildApplication(error) => error.fmt(f),
            Self::NativeLibs(error) => error.fmt(f),
            Self::Install(error) => error.fmt(f),
            Self::CreateStageLockDir { path, source } => write!(f, "create {}: {source}", path.display()),
            Self::InspectStageLock { path, source } => {
                write!(f, "inspect bundle staging lock {}: {source}", path.display())
            }
            Self::InvalidStageLockFile { path } => {
                write!(f, "bundle staging lock is not a regular file: {}", path.display())
            }
            Self::OpenStageLock { path, source } => write!(f, "open bundle staging lock {}: {source}", path.display()),
            Self::AcquireStageLock { path, source } => {
                write!(f, "another Acacia bundle build owns {}: {source}", path.display())
            }
            Self::SerializeManifest { source } => write!(f, "serialize editor package build manifest: {source}"),
            Self::IO { action, path, source } => write!(f, "{action} {}: {source}", path.display()),
            Self::CopyPath {
                source_path,
                destination,
                source,
            } => write!(
                f,
                "copy {} to {}: {source}",
                source_path.display(),
                destination.display()
            ),
            Self::SymlinkPath { link, target, source } => {
                write!(f, "symlink {} to {}: {source}", link.display(), target.display())
            }
            Self::MissingFileName { path } => write!(f, "missing file name for {}", path.display()),
            Self::Spawn { program, source } => write!(f, "failed to start {program}: {source}"),
            Self::NonZeroExit { program, args, status } => {
                write!(f, "{program} {} failed with ", args.join(" "))?;
                format_exit_status(*status, f)
            }
            Self::DesktopHostRequired => f.write_str("tool applications require a desktop host"),
            Self::MissingApplicationAsset { path } => {
                write!(f, "missing authored application asset: {}", path.display())
            }
            Self::MissingBinary { kind, path } => write!(f, "missing {kind} binary: {}", path.display()),
            Self::MissingStagedBundle { kind, path } => write!(f, "missing {kind}: {}", path.display()),
            Self::MissingAppName { path } => write!(f, "missing .app name: {}", path.display()),
            Self::MissingHeadedAppFeatures { app, package, features } => write!(
                f,
                "headed app '{app}' requires engine package '{package}' ({}), which is not compiled into \
                 acacia-dev-bundle; build with --features headed or run it through `just bundle`",
                features.join(", ")
            ),
            Self::MacosOptionsRequirePackage => {
                f.write_str("--signing-identity and --notarize-profile require --package")
            }
            Self::HeadlessMacosPackageUnsupported => f.write_str(
                "--package is not supported for headless macOS bundles; stage without --package or build a headed .app",
            ),
            Self::MacosOptionsRequireMacosHost => {
                f.write_str("--signing-identity and --notarize-profile are only valid for headed macOS .app packages")
            }
            Self::NotarizeRequiresNonAdHocIdentity => {
                f.write_str("--notarize-profile requires a non-ad-hoc --signing-identity")
            }
            Self::SigningIdentityFailed { identity, source } => {
                write!(f, "signing identity {identity} cannot sign: {source}")
            }
        }
    }
}

impl std::error::Error for BundleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ParseOptions(error) => Some(error),
            Self::WorkspaceRoot(error) => Some(error),
            Self::Platform(error) => Some(error),
            Self::EngineIdentity(error) => Some(error),
            Self::EngineSnapshot(error) => Some(error),
            Self::ToolRequirement(error) => Some(error),
            Self::BuildPlan(error) => Some(error),
            Self::BuildProfile(error) => Some(error),
            Self::EnginePackages(error) => Some(error),
            Self::DotnetSdk(error) => Some(error.as_ref()),
            Self::DotnetOutput(error) => Some(error.as_ref()),
            Self::EngineOutputRoot(error) => Some(error),
            Self::BuildApplication(error) => Some(error.as_ref()),
            Self::NativeLibs(error) => Some(error),
            Self::Install(error) => Some(error.as_ref()),
            Self::CreateStageLockDir { source, .. }
            | Self::InspectStageLock { source, .. }
            | Self::OpenStageLock { source, .. }
            | Self::IO { source, .. }
            | Self::CopyPath { source, .. }
            | Self::SymlinkPath { source, .. }
            | Self::Spawn { source, .. } => Some(source),
            Self::AcquireStageLock { source, .. } => Some(source),
            Self::SerializeManifest { source } => Some(source),
            Self::SigningIdentityFailed { source, .. } => Some(source.as_ref()),
            Self::UnknownCommand { .. }
            | Self::HelpUnsupportedInLibrary
            | Self::UnexpectedSelector { .. }
            | Self::EmptySelector
            | Self::UnknownSelector { .. }
            | Self::InvalidStageLockFile { .. }
            | Self::MissingFileName { .. }
            | Self::NonZeroExit { .. }
            | Self::DesktopHostRequired
            | Self::MissingApplicationAsset { .. }
            | Self::MissingBinary { .. }
            | Self::MissingStagedBundle { .. }
            | Self::MissingAppName { .. }
            | Self::MissingHeadedAppFeatures { .. }
            | Self::MacosOptionsRequirePackage
            | Self::HeadlessMacosPackageUnsupported
            | Self::MacosOptionsRequireMacosHost
            | Self::NotarizeRequiresNonAdHocIdentity => None,
        }
    }
}

impl From<ParseArgsError> for BundleError {
    fn from(error: ParseArgsError) -> Self {
        Self::ParseOptions(error)
    }
}

impl From<WorkspaceRootError> for BundleError {
    fn from(error: WorkspaceRootError) -> Self {
        Self::WorkspaceRoot(error)
    }
}

impl From<HostPlatformError> for BundleError {
    fn from(error: HostPlatformError) -> Self {
        Self::Platform(error)
    }
}

impl From<CaptureError> for BundleError {
    fn from(error: CaptureError) -> Self {
        Self::EngineIdentity(error)
    }
}

impl From<EngineSnapshotError> for BundleError {
    fn from(error: EngineSnapshotError) -> Self {
        Self::EngineSnapshot(error)
    }
}

impl From<ToolRequirementError> for BundleError {
    fn from(error: ToolRequirementError) -> Self {
        Self::ToolRequirement(error)
    }
}

impl From<EditorBuildPlanError> for BundleError {
    fn from(error: EditorBuildPlanError) -> Self {
        Self::BuildPlan(error)
    }
}

impl From<EditorBuildProfileError> for BundleError {
    fn from(error: EditorBuildProfileError) -> Self {
        Self::BuildProfile(error)
    }
}

impl From<EnginePackageError> for BundleError {
    fn from(error: EnginePackageError) -> Self {
        Self::EnginePackages(error)
    }
}

impl From<DotnetSdkError> for BundleError {
    fn from(error: DotnetSdkError) -> Self {
        Self::DotnetSdk(Box::new(error))
    }
}

impl From<DotnetOutputError> for BundleError {
    fn from(error: DotnetOutputError) -> Self {
        Self::DotnetOutput(Box::new(error))
    }
}

impl From<AcaciaPathError> for BundleError {
    fn from(error: AcaciaPathError) -> Self {
        Self::EngineOutputRoot(error)
    }
}

impl From<BuildError> for BundleError {
    fn from(error: BuildError) -> Self {
        Self::BuildApplication(Box::new(error))
    }
}

impl From<NativeLibsError> for BundleError {
    fn from(error: NativeLibsError) -> Self {
        Self::NativeLibs(error)
    }
}

impl From<InstallError> for BundleError {
    fn from(error: InstallError) -> Self {
        Self::Install(Box::new(error))
    }
}

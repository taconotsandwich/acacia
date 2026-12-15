use std::{fmt, io, path::PathBuf};

use acacia_dev_support::{ParseArgsError, WorkspaceRootError};
use acacia_engine_identity::capture::CaptureError;

use super::platform::HostPlatformError;

/// Failure while parsing, building, staging, packaging, or installing an Acacia
/// bundle.
#[derive(Debug)]
pub enum BundleError {
    UnknownCommand {
        command: String,
    },
    HelpUnsupportedInLibrary,
    ParseOptions(ParseArgsError),
    WorkspaceRoot(WorkspaceRootError),
    Platform(HostPlatformError),
    EngineIdentity(CaptureError),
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
    MissingHeadedAppFeatures,
    MacosOptionsRequirePackage,
    HeadlessMacosPackageUnsupported,
    MacosOptionsRequireMacosHost,
    Step(String),
}

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand { command } => write!(f, "unknown bundle command '{command}'"),
            Self::HelpUnsupportedInLibrary => f.write_str("--help is only supported by the public build command"),
            Self::ParseOptions(error) => error.fmt(f),
            Self::WorkspaceRoot(error) => error.fmt(f),
            Self::Platform(error) => error.fmt(f),
            Self::EngineIdentity(error) => error.fmt(f),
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
            Self::MissingHeadedAppFeatures => f.write_str(
                "the editor and launcher apps need acacia-dev-bundle built with \
                 --features acacia-ui,scripting-rs; run it through `just bundle`",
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
            Self::Step(message) => f.write_str(message),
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
            Self::CreateStageLockDir { source, .. }
            | Self::InspectStageLock { source, .. }
            | Self::OpenStageLock { source, .. } => Some(source),
            Self::AcquireStageLock { source, .. } => Some(source),
            Self::UnknownCommand { .. }
            | Self::HelpUnsupportedInLibrary
            | Self::InvalidStageLockFile { .. }
            | Self::MissingHeadedAppFeatures
            | Self::MacosOptionsRequirePackage
            | Self::HeadlessMacosPackageUnsupported
            | Self::MacosOptionsRequireMacosHost
            | Self::Step(_) => None,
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

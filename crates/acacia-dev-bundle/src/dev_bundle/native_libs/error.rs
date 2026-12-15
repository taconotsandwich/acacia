use std::{fmt, io, path::PathBuf, process::ExitStatus};

use acacia_dev_support::ToolRequirementError;
use acacia_native_libs::NativeLibraryError;

use crate::dev_bundle::process::format_exit_status;

/// Failure while discovering, staging, rewriting, or verifying pinned native
/// shared libraries in a bundle copy.
#[derive(Debug)]
pub enum NativeLibsError {
    ToolRequirement(ToolRequirementError),
    NativeLibrary(NativeLibraryError),
    Io {
        action: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    CopyPath {
        source_path: PathBuf,
        destination: PathBuf,
        source: io::Error,
    },
    StartCommand {
        program: String,
        source: io::Error,
    },
    CommandFailed {
        program: String,
        args: Vec<String>,
        status: ExitStatus,
    },
    ParseBinary {
        path: PathBuf,
        source: goblin::error::Error,
    },
    ToolIsSymlink {
        path: PathBuf,
    },
    MissingLicensesDir {
        library: PathBuf,
    },
    MultiplePrefixes {
        count: usize,
    },
    UniversalBinary {
        path: PathBuf,
    },
    UnfixedMachoDependency {
        loader: PathBuf,
        dependency: String,
    },
    MissingMachoDependency {
        loader: PathBuf,
        dependency: String,
    },
    DependencyMissingFileName {
        dependency: String,
    },
    DuplicateDylibName {
        name: String,
        first: PathBuf,
        second: PathBuf,
    },
    BuildMachineDependencies {
        problems: Vec<String>,
    },
}

impl fmt::Display for NativeLibsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ToolRequirement(error) => error.fmt(f),
            Self::NativeLibrary(error) => error.fmt(f),
            Self::Io { action, path, source } => write!(f, "{action} {}: {source}", path.display()),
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
            Self::StartCommand { program, source } => write!(f, "failed to start {program}: {source}"),
            Self::CommandFailed { program, args, status } => {
                write!(f, "{program} {} failed with ", args.join(" "))?;
                format_exit_status(*status, f)
            }
            Self::ParseBinary { path, source } => write!(f, "parse {}: {source}", path.display()),
            Self::ToolIsSymlink { path } => write!(
                f,
                "{} is a link; native libraries are bundled into real-file copies only",
                path.display()
            ),
            Self::MissingLicensesDir { library } => write!(
                f,
                "{} has no share/licenses beside its lib/ folder, so it cannot be bundled",
                library.display()
            ),
            Self::MultiplePrefixes { count } => {
                write!(f, "native libraries come from {count} prefixes; a bundle takes one")
            }
            Self::UniversalBinary { path } => {
                write!(f, "{} is a universal binary, which is not bundled", path.display())
            }
            Self::UnfixedMachoDependency { loader, dependency } => write!(
                f,
                "{} loads {dependency}, which names no fixed place to copy it from",
                loader.display()
            ),
            Self::MissingMachoDependency { loader, dependency } => {
                write!(f, "{} loads {dependency}, which does not exist", loader.display())
            }
            Self::DependencyMissingFileName { dependency } => write!(f, "{dependency} has no file name"),
            Self::DuplicateDylibName { name, first, second } => {
                write!(
                    f,
                    "two dylibs are named {name}: {} and {}",
                    first.display(),
                    second.display()
                )
            }
            Self::BuildMachineDependencies { problems } => {
                write!(
                    f,
                    "the bundle still depends on its build machine:\n{}",
                    problems.join("\n")
                )
            }
        }
    }
}

impl std::error::Error for NativeLibsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ToolRequirement(error) => Some(error),
            Self::NativeLibrary(error) => Some(error),
            Self::Io { source, .. } | Self::CopyPath { source, .. } | Self::StartCommand { source, .. } => Some(source),
            Self::ParseBinary { source, .. } => Some(source),
            Self::CommandFailed { .. }
            | Self::ToolIsSymlink { .. }
            | Self::MissingLicensesDir { .. }
            | Self::MultiplePrefixes { .. }
            | Self::UniversalBinary { .. }
            | Self::UnfixedMachoDependency { .. }
            | Self::MissingMachoDependency { .. }
            | Self::DependencyMissingFileName { .. }
            | Self::DuplicateDylibName { .. }
            | Self::BuildMachineDependencies { .. } => None,
        }
    }
}

impl From<ToolRequirementError> for NativeLibsError {
    fn from(error: ToolRequirementError) -> Self {
        Self::ToolRequirement(error)
    }
}

impl From<NativeLibraryError> for NativeLibsError {
    fn from(error: NativeLibraryError) -> Self {
        Self::NativeLibrary(error)
    }
}

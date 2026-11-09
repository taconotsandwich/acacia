use std::{fmt, path::PathBuf};

use super::{ExecutableRole, RequiredExecutableArtifact};

#[derive(Debug)]
pub(crate) enum ExecutableArtifactError {
    EnvironmentMissing {
        role: ExecutableRole,
        variable: &'static str,
    },
    NotAbsolute {
        role: ExecutableRole,
        candidate: PathBuf,
    },
    Resolve {
        role: ExecutableRole,
        candidate: PathBuf,
        source: std::io::Error,
    },
    NotCanonical {
        role: ExecutableRole,
        candidate: PathBuf,
        canonical_path: PathBuf,
    },
    WrongFileName {
        role: ExecutableRole,
        canonical_path: PathBuf,
        expected: String,
    },
    Metadata {
        role: ExecutableRole,
        canonical_path: PathBuf,
        source: std::io::Error,
    },
    NotRegularFile {
        role: ExecutableRole,
        canonical_path: PathBuf,
    },
    NotExecutable {
        role: ExecutableRole,
        canonical_path: PathBuf,
    },
    Read {
        role: ExecutableRole,
        canonical_path: PathBuf,
        source: std::io::Error,
    },
    Empty {
        role: ExecutableRole,
        canonical_path: PathBuf,
    },
    TooLarge {
        role: ExecutableRole,
        canonical_path: PathBuf,
        byte_length: u64,
        max_byte_length: u64,
    },
    ChangedDuringRead {
        role: ExecutableRole,
        canonical_path: PathBuf,
    },
    Changed {
        expected: Box<RequiredExecutableArtifact>,
        observed: Box<RequiredExecutableArtifact>,
    },
    HostIsolation {
        role: ExecutableRole,
        source: ExecutableHostError,
    },
    Copy {
        role: ExecutableRole,
        source_path: PathBuf,
        destination: PathBuf,
        source: std::io::Error,
    },
    CopyMismatch {
        expected: Box<RequiredExecutableArtifact>,
        observed: Box<RequiredExecutableArtifact>,
    },
}

#[derive(Debug)]
pub(crate) enum ExecutableHostError {
    DirectoryNotAbsolute {
        directory: PathBuf,
    },
    DirectoryMetadata {
        directory: PathBuf,
        source: std::io::Error,
    },
    DirectorySymlink {
        directory: PathBuf,
    },
    DirectoryNotDirectory {
        directory: PathBuf,
    },
    DirectoryResolve {
        directory: PathBuf,
        source: std::io::Error,
    },
    DirectoryNotCanonical {
        directory: PathBuf,
        canonical_directory: PathBuf,
    },
    DirectoryChanged {
        directory: PathBuf,
    },
    DestinationOutsideDirectory {
        directory: PathBuf,
        destination: PathBuf,
    },
    DestinationMetadata {
        destination: PathBuf,
        source: std::io::Error,
    },
    DestinationExists {
        destination: PathBuf,
    },
    HostedPathResolve {
        destination: PathBuf,
        source: std::io::Error,
    },
    HostedPathEscaped {
        directory: PathBuf,
        destination: PathBuf,
        canonical_path: PathBuf,
    },
    HostedPathChanged {
        destination: PathBuf,
    },
}

impl fmt::Display for ExecutableHostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DirectoryNotAbsolute { directory } => write!(
                formatter,
                "isolated host directory `{}` is not absolute",
                directory.display()
            ),
            Self::DirectoryMetadata { directory, source } => write!(
                formatter,
                "cannot inspect isolated host directory `{}`: {source}",
                directory.display()
            ),
            Self::DirectorySymlink { directory } => write!(
                formatter,
                "isolated host directory `{}` is a symbolic link",
                directory.display()
            ),
            Self::DirectoryNotDirectory { directory } => write!(
                formatter,
                "isolated host directory `{}` is not a directory",
                directory.display()
            ),
            Self::DirectoryResolve { directory, source } => write!(
                formatter,
                "cannot resolve isolated host directory `{}`: {source}",
                directory.display()
            ),
            Self::DirectoryNotCanonical {
                directory,
                canonical_directory,
            } => write!(
                formatter,
                "isolated host directory `{}` is not canonical `{}`",
                directory.display(),
                canonical_directory.display()
            ),
            Self::DirectoryChanged { directory } => write!(
                formatter,
                "isolated host directory `{}` changed while it was retained",
                directory.display()
            ),
            Self::DestinationOutsideDirectory {
                directory,
                destination,
            } => write!(
                formatter,
                "isolated destination `{}` is not directly under host directory `{}`",
                destination.display(),
                directory.display()
            ),
            Self::DestinationMetadata {
                destination,
                source,
            } => write!(
                formatter,
                "cannot inspect isolated destination `{}`: {source}",
                destination.display()
            ),
            Self::DestinationExists { destination } => write!(
                formatter,
                "isolated destination `{}` already exists",
                destination.display()
            ),
            Self::HostedPathResolve {
                destination,
                source,
            } => write!(
                formatter,
                "cannot resolve hosted executable `{}`: {source}",
                destination.display()
            ),
            Self::HostedPathEscaped {
                directory,
                destination,
                canonical_path,
            } => write!(
                formatter,
                "hosted executable `{}` resolved to `{}` outside exact host directory `{}`",
                destination.display(),
                canonical_path.display(),
                directory.display()
            ),
            Self::HostedPathChanged { destination } => write!(
                formatter,
                "hosted executable `{}` no longer names the created file",
                destination.display()
            ),
        }
    }
}

impl fmt::Display for ExecutableArtifactError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EnvironmentMissing { role, variable } => {
                write!(
                    formatter,
                    "{role:?} requires environment variable `{variable}`"
                )
            }
            Self::NotAbsolute { role, candidate } => {
                write!(
                    formatter,
                    "{role:?} path `{}` is not absolute",
                    candidate.display()
                )
            }
            Self::Resolve {
                role,
                candidate,
                source,
            } => write!(
                formatter,
                "cannot resolve {role:?} path `{}`: {source}",
                candidate.display()
            ),
            Self::NotCanonical {
                role,
                candidate,
                canonical_path,
            } => write!(
                formatter,
                "{role:?} path `{}` is not canonical `{}`",
                candidate.display(),
                canonical_path.display()
            ),
            Self::WrongFileName {
                role,
                canonical_path,
                expected,
            } => write!(
                formatter,
                "{role:?} path `{}` does not have required name `{expected}`",
                canonical_path.display()
            ),
            Self::Metadata {
                role,
                canonical_path,
                source,
            } => write!(
                formatter,
                "cannot inspect {role:?} path `{}`: {source}",
                canonical_path.display()
            ),
            Self::NotRegularFile {
                role,
                canonical_path,
            } => write!(
                formatter,
                "{role:?} path `{}` is not a regular file",
                canonical_path.display()
            ),
            Self::NotExecutable {
                role,
                canonical_path,
            } => write!(
                formatter,
                "{role:?} path `{}` is not executable",
                canonical_path.display()
            ),
            Self::Read {
                role,
                canonical_path,
                source,
            } => write!(
                formatter,
                "cannot read {role:?} path `{}`: {source}",
                canonical_path.display()
            ),
            Self::Empty {
                role,
                canonical_path,
            } => write!(
                formatter,
                "{role:?} path `{}` is empty",
                canonical_path.display()
            ),
            Self::TooLarge {
                role,
                canonical_path,
                byte_length,
                max_byte_length,
            } => write!(
                formatter,
                "{role:?} path `{}` is {byte_length} bytes, exceeding the {max_byte_length}-byte \
                 limit",
                canonical_path.display()
            ),
            Self::ChangedDuringRead {
                role,
                canonical_path,
            } => write!(
                formatter,
                "{role:?} path `{}` changed while its bytes were read",
                canonical_path.display()
            ),
            Self::Changed { expected, observed } => write!(
                formatter,
                "{:?} executable changed at `{}`: expected {} bytes {}, identity {:?}, \
                 permissions {:?}; observed {} bytes {}, identity {:?}, permissions {:?}",
                expected.role,
                expected.identity.canonical_path.display(),
                expected.identity.byte_length,
                expected.identity.sha256,
                expected.identity.platform_identity,
                expected.identity.permission_identity,
                observed.identity.byte_length,
                observed.identity.sha256,
                observed.identity.platform_identity,
                observed.identity.permission_identity
            ),
            Self::HostIsolation { role, source } => {
                write!(
                    formatter,
                    "{role:?} executable host isolation failed: {source}"
                )
            }
            Self::Copy {
                role,
                source_path,
                destination,
                source,
            } => write!(
                formatter,
                "cannot copy {role:?} executable `{}` to isolated host `{}`: {source}",
                source_path.display(),
                destination.display()
            ),
            Self::CopyMismatch { expected, observed } => write!(
                formatter,
                "isolated {:?} executable at `{}` differs from retained {} bytes {}: observed {} \
                 bytes {}",
                expected.role,
                observed.identity.canonical_path.display(),
                expected.identity.byte_length,
                expected.identity.sha256,
                observed.identity.byte_length,
                observed.identity.sha256
            ),
        }
    }
}

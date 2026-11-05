use std::{
    ffi::OsStr,
    fmt,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use super::{
    ExecutableRole, RequiredExecutableArtifact,
    capture::{open_directory_no_follow, same_file_identity},
};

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

pub(super) struct PreparedHostDestination {
    pub(super) directory: PathBuf,
    pub(super) destination: PathBuf,
    directory_file: File,
}

pub(super) fn prepare_host_destination(
    directory: &Path,
    destination: &Path,
) -> Result<PreparedHostDestination, ExecutableHostError> {
    if !directory.is_absolute() {
        return Err(ExecutableHostError::DirectoryNotAbsolute {
            directory: directory.to_path_buf(),
        });
    }
    let metadata = fs::symlink_metadata(directory).map_err(|source| {
        ExecutableHostError::DirectoryMetadata {
            directory: directory.to_path_buf(),
            source,
        }
    })?;
    if metadata.file_type().is_symlink() {
        return Err(ExecutableHostError::DirectorySymlink {
            directory: directory.to_path_buf(),
        });
    }
    if !metadata.is_dir() {
        return Err(ExecutableHostError::DirectoryNotDirectory {
            directory: directory.to_path_buf(),
        });
    }
    let canonical_directory =
        directory
            .canonicalize()
            .map_err(|source| ExecutableHostError::DirectoryResolve {
                directory: directory.to_path_buf(),
                source,
            })?;
    if canonical_directory != directory {
        return Err(ExecutableHostError::DirectoryNotCanonical {
            directory: directory.to_path_buf(),
            canonical_directory,
        });
    }
    let directory_file = open_directory_no_follow(directory).map_err(|source| {
        ExecutableHostError::DirectoryMetadata {
            directory: directory.to_path_buf(),
            source,
        }
    })?;
    let opened =
        directory_file
            .metadata()
            .map_err(|source| ExecutableHostError::DirectoryMetadata {
                directory: directory.to_path_buf(),
                source,
            })?;
    if !opened.is_dir() || !same_file_identity(&opened, &metadata) {
        return Err(ExecutableHostError::DirectoryChanged {
            directory: directory.to_path_buf(),
        });
    }
    if !destination.is_absolute() || destination.parent() != Some(directory) {
        return Err(ExecutableHostError::DestinationOutsideDirectory {
            directory: directory.to_path_buf(),
            destination: destination.to_path_buf(),
        });
    }
    match fs::symlink_metadata(destination) {
        Ok(_) => {
            return Err(ExecutableHostError::DestinationExists {
                destination: destination.to_path_buf(),
            });
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(ExecutableHostError::DestinationMetadata {
                destination: destination.to_path_buf(),
                source,
            });
        }
    }
    Ok(PreparedHostDestination {
        directory: directory.to_path_buf(),
        destination: destination.to_path_buf(),
        directory_file,
    })
}

pub(super) fn validate_hosted_path(
    prepared: &PreparedHostDestination,
    hosted_file: &File,
) -> Result<PathBuf, ExecutableHostError> {
    prepared.validate_directory_binding()?;
    let opened =
        hosted_file
            .metadata()
            .map_err(|source| ExecutableHostError::DestinationMetadata {
                destination: prepared.destination.clone(),
                source,
            })?;
    let named = fs::symlink_metadata(&prepared.destination).map_err(|source| {
        ExecutableHostError::HostedPathResolve {
            destination: prepared.destination.clone(),
            source,
        }
    })?;
    if !opened.is_file() || !named.is_file() || !same_file_identity(&opened, &named) {
        return Err(ExecutableHostError::HostedPathChanged {
            destination: prepared.destination.clone(),
        });
    }
    let canonical_path = prepared.destination.canonicalize().map_err(|source| {
        ExecutableHostError::HostedPathResolve {
            destination: prepared.destination.clone(),
            source,
        }
    })?;
    if canonical_path != prepared.destination
        || canonical_path.parent() != Some(prepared.directory.as_path())
    {
        return Err(ExecutableHostError::HostedPathEscaped {
            directory: prepared.directory.clone(),
            destination: prepared.destination.clone(),
            canonical_path,
        });
    }
    Ok(canonical_path)
}

impl PreparedHostDestination {
    pub(super) fn create_new_file(&self) -> io::Result<File> {
        #[cfg(unix)]
        {
            use std::{
                ffi::CString,
                os::{
                    fd::{AsRawFd as _, FromRawFd as _},
                    unix::ffi::OsStrExt as _,
                },
            };

            let name = CString::new(self.file_name().as_bytes())
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
            let descriptor = unsafe {
                libc::openat(
                    self.directory_file.as_raw_fd(),
                    name.as_ptr(),
                    libc::O_CLOEXEC
                        | libc::O_CREAT
                        | libc::O_EXCL
                        | libc::O_NOFOLLOW
                        | libc::O_RDWR,
                    0o600,
                )
            };
            if descriptor == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(unsafe { File::from_raw_fd(descriptor) })
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;

            const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            std::fs::OpenOptions::new()
                .create_new(true)
                .read(true)
                .write(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&self.destination)
        }
        #[cfg(not(any(unix, windows)))]
        std::fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&self.destination)
    }

    #[cfg_attr(target_os = "linux", allow(clippy::unnecessary_cast))]
    pub(super) fn remove_created_file_if_same(&self, created: &File) {
        #[cfg(unix)]
        {
            use std::{
                ffi::CString,
                mem::MaybeUninit,
                os::{
                    fd::AsRawFd as _,
                    unix::{ffi::OsStrExt as _, fs::MetadataExt as _},
                },
            };

            let Ok(name) = CString::new(self.file_name().as_bytes()) else {
                return;
            };
            let Ok(created_metadata) = created.metadata() else {
                return;
            };
            let mut named = MaybeUninit::<libc::stat>::uninit();
            let inspected = unsafe {
                libc::fstatat(
                    self.directory_file.as_raw_fd(),
                    name.as_ptr(),
                    named.as_mut_ptr(),
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            };
            if inspected == -1 {
                return;
            }
            let named = unsafe { named.assume_init() };
            if named.st_dev as u64 != created_metadata.dev()
                || named.st_ino != created_metadata.ino()
                || named.st_mode & libc::S_IFMT != libc::S_IFREG
            {
                return;
            }
            let _ = unsafe { libc::unlinkat(self.directory_file.as_raw_fd(), name.as_ptr(), 0) };
        }
        #[cfg(not(unix))]
        let _ = created;
    }

    fn validate_directory_binding(&self) -> Result<(), ExecutableHostError> {
        let opened = self.directory_file.metadata().map_err(|source| {
            ExecutableHostError::DirectoryMetadata {
                directory: self.directory.clone(),
                source,
            }
        })?;
        let named = fs::symlink_metadata(&self.directory).map_err(|source| {
            ExecutableHostError::DirectoryMetadata {
                directory: self.directory.clone(),
                source,
            }
        })?;
        if opened.is_dir() && named.is_dir() && same_file_identity(&opened, &named) {
            Ok(())
        } else {
            Err(ExecutableHostError::DirectoryChanged {
                directory: self.directory.clone(),
            })
        }
    }

    fn file_name(&self) -> &OsStr {
        self.destination
            .file_name()
            .expect("prepared destination is a direct child")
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

use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use super::{
    capture::{open_directory_no_follow, same_file_identity},
    error::ExecutableHostError,
};

pub(super) struct PreparedHostDestination {
    pub(super) directory: PathBuf,
    pub(super) destination: PathBuf,
    directory_file: File,
}

pub(super) fn ensure_host_subdirectory(parent: &Path, child: &Path) -> Result<(), ExecutableHostError> {
    validate_host_directory(parent)?;
    if !child.is_absolute() || child.parent() != Some(parent) {
        return Err(ExecutableHostError::DestinationOutsideDirectory {
            directory: parent.to_path_buf(),
            destination: child.to_path_buf(),
        });
    }
    match fs::symlink_metadata(child) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(ExecutableHostError::DirectorySymlink {
                    directory: child.to_path_buf(),
                });
            }
            if !metadata.is_dir() {
                return Err(ExecutableHostError::DirectoryNotDirectory {
                    directory: child.to_path_buf(),
                });
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(child).map_err(|source| ExecutableHostError::DirectoryMetadata {
                directory: child.to_path_buf(),
                source,
            })?;
        }
        Err(source) => {
            return Err(ExecutableHostError::DirectoryMetadata {
                directory: child.to_path_buf(),
                source,
            });
        }
    }
    validate_host_directory(child)?;
    Ok(())
}

pub(super) fn prepare_host_destination(
    directory: &Path,
    destination: &Path,
) -> Result<PreparedHostDestination, ExecutableHostError> {
    let directory_file = validate_host_directory(directory)?;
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

fn validate_host_directory(directory: &Path) -> Result<File, ExecutableHostError> {
    if !directory.is_absolute() {
        return Err(ExecutableHostError::DirectoryNotAbsolute {
            directory: directory.to_path_buf(),
        });
    }
    let metadata = fs::symlink_metadata(directory).map_err(|source| ExecutableHostError::DirectoryMetadata {
        directory: directory.to_path_buf(),
        source,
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
    let canonical_directory = directory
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
    let directory_file =
        open_directory_no_follow(directory).map_err(|source| ExecutableHostError::DirectoryMetadata {
            directory: directory.to_path_buf(),
            source,
        })?;
    let opened = directory_file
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
    Ok(directory_file)
}

pub(super) fn validate_hosted_path(
    prepared: &PreparedHostDestination,
    hosted_file: &File,
) -> Result<PathBuf, ExecutableHostError> {
    prepared.validate_directory_binding()?;
    let opened = hosted_file
        .metadata()
        .map_err(|source| ExecutableHostError::DestinationMetadata {
            destination: prepared.destination.clone(),
            source,
        })?;
    let named =
        fs::symlink_metadata(&prepared.destination).map_err(|source| ExecutableHostError::HostedPathResolve {
            destination: prepared.destination.clone(),
            source,
        })?;
    if !opened.is_file() || !named.is_file() || !same_file_identity(&opened, &named) {
        return Err(ExecutableHostError::HostedPathChanged {
            destination: prepared.destination.clone(),
        });
    }
    let canonical_path =
        prepared
            .destination
            .canonicalize()
            .map_err(|source| ExecutableHostError::HostedPathResolve {
                destination: prepared.destination.clone(),
                source,
            })?;
    if canonical_path != prepared.destination || canonical_path.parent() != Some(prepared.directory.as_path()) {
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

            let name =
                CString::new(self.file_name().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
            // SAFETY: `self.directory_file` is the directory `File` this value owns, so its raw
            // descriptor stays open for the call; `name` is a `CString` alive until the end of this
            // block, so `name.as_ptr()` is a valid NUL-terminated relative path; `O_CREAT` is set,
            // so the variadic mode argument `0o600` is supplied as `openat` requires.
            let descriptor = unsafe {
                libc::openat(
                    self.directory_file.as_raw_fd(),
                    name.as_ptr(),
                    libc::O_CLOEXEC | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_RDWR,
                    0o600,
                )
            };
            if descriptor == -1 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `descriptor` was just returned by a successful `openat` (the `-1` case
            // returned above), so it is an open descriptor that nothing else owns or will close;
            // the `File` takes sole ownership of it.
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
            // SAFETY: `self.directory_file` keeps the directory descriptor open for the call,
            // `name` is a live `CString` and so a valid NUL-terminated path, and
            // `named.as_mut_ptr()` points to stack storage sized and aligned for one `libc::stat`,
            // the only memory `fstatat` writes.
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
            // SAFETY: `fstatat` did not return `-1` (checked above), and on success it fills the
            // whole `stat` buffer it was given, so `named` is initialized.
            let named = unsafe { named.assume_init() };
            if named.st_dev as u64 != created_metadata.dev()
                || named.st_ino != created_metadata.ino()
                || named.st_mode & libc::S_IFMT != libc::S_IFREG
            {
                return;
            }
            // SAFETY: `unlinkat` only reads `name`, a live NUL-terminated `CString`, relative to
            // the still-open descriptor owned by `self.directory_file`; flag `0` requests a plain
            // file unlink, and no Rust memory is written.
            let _ = unsafe { libc::unlinkat(self.directory_file.as_raw_fd(), name.as_ptr(), 0) };
        }
        #[cfg(not(unix))]
        let _ = created;
    }

    fn validate_directory_binding(&self) -> Result<(), ExecutableHostError> {
        let opened = self
            .directory_file
            .metadata()
            .map_err(|source| ExecutableHostError::DirectoryMetadata {
                directory: self.directory.clone(),
                source,
            })?;
        let named = fs::symlink_metadata(&self.directory).map_err(|source| ExecutableHostError::DirectoryMetadata {
            directory: self.directory.clone(),
            source,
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

use std::{
    fmt,
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read as _},
    path::{Path, PathBuf},
};

use sha2::{Digest as _, Sha256};

use super::{ArtifactDigest, ExecutableArtifactError, ExecutableFileIdentity, ExecutableRole};

// The cap describes a shipped-shaped executable, not a build-tree one, which is
// why every fixture build that feeds it is built without debuginfo.
pub(crate) const MAX_SHIPPED_EXECUTABLE_BYTES: u64 = 256 * 1024 * 1024;

// A host or toolchain program a lease or probe retains (a compiler driver, a
// linker, Cargo) ships in its own release's shape, which no build here makes
// smaller: the pinned LLVM release's clang driver alone is about 270 MiB. Its
// identity is read under this bound instead, so that read still ends.
pub(crate) const MAX_TOOLCHAIN_EXECUTABLE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PlatformFileIdentity {
    #[cfg(unix)]
    Unix { device: u64, inode: u64 },
    #[cfg(windows)]
    Windows { volume_serial: u32, file_index: u64 },
}

impl PlatformFileIdentity {
    pub(super) fn token(self) -> String {
        match self {
            #[cfg(unix)]
            Self::Unix { device, inode } => format!("unix:{device}:{inode}"),
            #[cfg(windows)]
            Self::Windows {
                volume_serial,
                file_index,
            } => format!("windows:{volume_serial}:{file_index}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PermissionIdentity {
    #[cfg(unix)]
    UnixMode(u32),
    #[cfg(not(unix))]
    ReadOnly(bool),
}

impl PermissionIdentity {
    pub(super) fn token(self) -> String {
        match self {
            #[cfg(unix)]
            Self::UnixMode(mode) => format!("unix:{mode:o}"),
            #[cfg(not(unix))]
            Self::ReadOnly(read_only) => format!("readonly:{read_only}"),
        }
    }
}

pub(super) struct CapturedExecutable {
    pub(super) identity: ExecutableFileIdentity,
    pub(super) file: File,
    pub(super) permissions: fs::Permissions,
    pub(super) metadata: Metadata,
    /// The bound the executable was read under, which a copy keeps.
    pub(super) max_byte_length: u64,
}

#[derive(Clone, Debug)]
pub(super) struct CapturedExecutableIdentity {
    pub(super) canonical_path: PathBuf,
    pub(super) byte_length: u64,
    pub(super) platform_identity: Option<PlatformFileIdentity>,
    pub(super) permission_identity: PermissionIdentity,
    pub(super) metadata: Metadata,
}

#[derive(Debug)]
pub(super) enum ExecutableCaptureError {
    NotAbsolute {
        candidate: PathBuf,
    },
    Resolve {
        candidate: PathBuf,
        source: io::Error,
    },
    NotCanonical {
        candidate: PathBuf,
        canonical_path: PathBuf,
    },
    Metadata {
        canonical_path: PathBuf,
        source: io::Error,
    },
    NotRegularFile {
        canonical_path: PathBuf,
    },
    NotExecutable {
        canonical_path: PathBuf,
    },
    Read {
        canonical_path: PathBuf,
        source: io::Error,
    },
    Empty {
        canonical_path: PathBuf,
    },
    TooLarge {
        canonical_path: PathBuf,
        byte_length: u64,
        max_byte_length: u64,
    },
    ChangedDuringRead {
        canonical_path: PathBuf,
    },
}

impl ExecutableCaptureError {
    pub(super) fn with_role(self, role: ExecutableRole) -> ExecutableArtifactError {
        match self {
            Self::NotAbsolute { candidate } => ExecutableArtifactError::NotAbsolute { role, candidate },
            Self::Resolve { candidate, source } => ExecutableArtifactError::Resolve {
                role,
                candidate,
                source,
            },
            Self::NotCanonical {
                candidate,
                canonical_path,
            } => ExecutableArtifactError::NotCanonical {
                role,
                candidate,
                canonical_path,
            },
            Self::Metadata { canonical_path, source } => ExecutableArtifactError::Metadata {
                role,
                canonical_path,
                source,
            },
            Self::NotRegularFile { canonical_path } => ExecutableArtifactError::NotRegularFile { role, canonical_path },
            Self::NotExecutable { canonical_path } => ExecutableArtifactError::NotExecutable { role, canonical_path },
            Self::Read { canonical_path, source } => ExecutableArtifactError::Read {
                role,
                canonical_path,
                source,
            },
            Self::Empty { canonical_path } => ExecutableArtifactError::Empty { role, canonical_path },
            Self::TooLarge {
                canonical_path,
                byte_length,
                max_byte_length,
            } => ExecutableArtifactError::TooLarge {
                role,
                canonical_path,
                byte_length,
                max_byte_length,
            },
            Self::ChangedDuringRead { canonical_path } => {
                ExecutableArtifactError::ChangedDuringRead { role, canonical_path }
            }
        }
    }
}

impl fmt::Display for ExecutableCaptureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAbsolute { candidate } => {
                write!(formatter, "executable path `{}` is not absolute", candidate.display())
            }
            Self::Resolve { candidate, source } => write!(
                formatter,
                "cannot resolve executable path `{}`: {source}",
                candidate.display()
            ),
            Self::NotCanonical {
                candidate,
                canonical_path,
            } => write!(
                formatter,
                "executable path `{}` is not canonical `{}`",
                candidate.display(),
                canonical_path.display()
            ),
            Self::Metadata { canonical_path, source } => write!(
                formatter,
                "cannot inspect executable path `{}`: {source}",
                canonical_path.display()
            ),
            Self::NotRegularFile { canonical_path } => write!(
                formatter,
                "executable path `{}` is not a regular file",
                canonical_path.display()
            ),
            Self::NotExecutable { canonical_path } => write!(
                formatter,
                "executable path `{}` is not executable",
                canonical_path.display()
            ),
            Self::Read { canonical_path, source } => write!(
                formatter,
                "cannot read executable path `{}`: {source}",
                canonical_path.display()
            ),
            Self::Empty { canonical_path } => {
                write!(formatter, "executable path `{}` is empty", canonical_path.display())
            }
            Self::TooLarge {
                canonical_path,
                byte_length,
                max_byte_length,
            } => write!(
                formatter,
                "executable path `{}` is {byte_length} bytes, exceeding the \
                 {max_byte_length}-byte limit",
                canonical_path.display()
            ),
            Self::ChangedDuringRead { canonical_path } => write!(
                formatter,
                "executable path `{}` changed while its bytes were read",
                canonical_path.display()
            ),
        }
    }
}

/// Captures the executable at `candidate`, refusing one over `max_byte_length`
/// bytes: [`MAX_SHIPPED_EXECUTABLE_BYTES`] or
/// [`MAX_TOOLCHAIN_EXECUTABLE_BYTES`].
pub(super) fn capture_executable(
    candidate: PathBuf,
    max_byte_length: u64,
) -> Result<CapturedExecutable, ExecutableCaptureError> {
    let (canonical_path, mut file, metadata) = open_checked_executable(candidate)?;
    if metadata.len() > max_byte_length {
        return Err(ExecutableCaptureError::TooLarge {
            canonical_path,
            byte_length: metadata.len(),
            max_byte_length,
        });
    }
    let observed_bytes = hash_bounded(&mut file, max_byte_length).map_err(|source| ExecutableCaptureError::Read {
        canonical_path: canonical_path.clone(),
        source,
    })?;
    if observed_bytes.byte_length > max_byte_length {
        return Err(ExecutableCaptureError::TooLarge {
            canonical_path,
            byte_length: observed_bytes.byte_length,
            max_byte_length,
        });
    }
    if observed_bytes.byte_length == 0 {
        return Err(ExecutableCaptureError::Empty { canonical_path });
    }
    let observed = file.metadata().map_err(|source| ExecutableCaptureError::Metadata {
        canonical_path: canonical_path.clone(),
        source,
    })?;
    let named_after = fs::symlink_metadata(&canonical_path).map_err(|source| ExecutableCaptureError::Metadata {
        canonical_path: canonical_path.clone(),
        source,
    })?;
    if !stable_metadata(&metadata, &observed)
        || !same_named_file(&observed, &named_after)
        || observed.len() != observed_bytes.byte_length
    {
        return Err(ExecutableCaptureError::ChangedDuringRead { canonical_path });
    }
    let permission_identity = permission_identity(&observed);
    Ok(CapturedExecutable {
        identity: ExecutableFileIdentity {
            canonical_path,
            sha256: observed_bytes.sha256,
            byte_length: observed_bytes.byte_length,
            platform_identity: platform_file_identity(&observed),
            permission_identity: Some(permission_identity),
        },
        file,
        permissions: observed.permissions(),
        metadata: observed,
        max_byte_length,
    })
}

/// Captures metadata identity of an already-running executable without reading
/// its full body into the shipped-executable byte limit.
pub(super) fn capture_executable_identity(
    candidate: PathBuf,
) -> Result<CapturedExecutableIdentity, ExecutableCaptureError> {
    let (canonical_path, file, metadata) = open_checked_executable(candidate)?;
    let observed = file.metadata().map_err(|source| ExecutableCaptureError::Metadata {
        canonical_path: canonical_path.clone(),
        source,
    })?;
    let named_after = fs::symlink_metadata(&canonical_path).map_err(|source| ExecutableCaptureError::Metadata {
        canonical_path: canonical_path.clone(),
        source,
    })?;
    if !stable_metadata(&metadata, &observed) || !same_named_file(&observed, &named_after) {
        return Err(ExecutableCaptureError::ChangedDuringRead { canonical_path });
    }
    Ok(CapturedExecutableIdentity {
        canonical_path,
        byte_length: observed.len(),
        platform_identity: platform_file_identity(&observed),
        permission_identity: permission_identity(&observed),
        metadata: observed,
    })
}

fn open_checked_executable(candidate: PathBuf) -> Result<(PathBuf, File, Metadata), ExecutableCaptureError> {
    if !candidate.is_absolute() {
        return Err(ExecutableCaptureError::NotAbsolute { candidate });
    }
    let canonical_path = candidate
        .canonicalize()
        .map_err(|source| ExecutableCaptureError::Resolve {
            candidate: candidate.clone(),
            source,
        })?;
    if canonical_path != candidate {
        return Err(ExecutableCaptureError::NotCanonical {
            candidate,
            canonical_path,
        });
    }
    let file = open_file_no_follow(&canonical_path).map_err(|source| ExecutableCaptureError::Read {
        canonical_path: canonical_path.clone(),
        source,
    })?;
    let metadata = file.metadata().map_err(|source| ExecutableCaptureError::Metadata {
        canonical_path: canonical_path.clone(),
        source,
    })?;
    let named = fs::symlink_metadata(&canonical_path).map_err(|source| ExecutableCaptureError::Metadata {
        canonical_path: canonical_path.clone(),
        source,
    })?;
    if !metadata.is_file() || !named.is_file() {
        return Err(ExecutableCaptureError::NotRegularFile { canonical_path });
    }
    if !same_named_file(&metadata, &named) {
        return Err(ExecutableCaptureError::ChangedDuringRead { canonical_path });
    }
    if !permissions_are_executable(&metadata) {
        return Err(ExecutableCaptureError::NotExecutable { canonical_path });
    }
    if metadata.len() == 0 {
        return Err(ExecutableCaptureError::Empty { canonical_path });
    }
    Ok((canonical_path, file, metadata))
}

fn open_file_no_follow(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        options.custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;

        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_SHARE_READ: u32 = 0x0000_0001;
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

pub(super) fn open_directory_no_follow(directory: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        options.custom_flags(libc::O_CLOEXEC | libc::O_DIRECTORY | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;

        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_SHARE_READ: u32 = 0x0000_0001;
        const FILE_SHARE_WRITE: u32 = 0x0000_0002;
        options
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(directory)
}

struct StreamedIdentity {
    sha256: ArtifactDigest,
    byte_length: u64,
}

fn hash_bounded(file: &mut File, max_byte_length: u64) -> io::Result<StreamedIdentity> {
    let mut hasher = Sha256::new();
    let mut byte_length = 0_u64;
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        let remaining = max_byte_length.saturating_sub(byte_length);
        let request = usize::try_from((remaining + 1).min(chunk.len() as u64))
            .expect("bounded executable chunk length fits usize");
        let read = file.read(&mut chunk[..request])?;
        if read == 0 {
            break;
        }
        byte_length = byte_length
            .checked_add(read as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "byte length overflow"))?;
        hasher.update(&chunk[..read]);
        if byte_length > max_byte_length {
            break;
        }
    }
    Ok(StreamedIdentity {
        sha256: ArtifactDigest::from_bytes(hasher.finalize().into()),
        byte_length,
    })
}

fn same_named_file(opened: &Metadata, named: &Metadata) -> bool {
    opened.is_file() && named.is_file() && same_file_identity(opened, named)
}

pub(super) fn same_file_identity(opened: &Metadata, named: &Metadata) -> bool {
    let opened_identity = platform_file_identity(opened);
    opened_identity.is_some() && opened_identity == platform_file_identity(named)
}

pub(super) fn stable_metadata(before: &Metadata, after: &Metadata) -> bool {
    before.len() == after.len()
        && platform_file_identity(before) == platform_file_identity(after)
        && permission_identity(before) == permission_identity(after)
        && platform_change_identity(before) == platform_change_identity(after)
}

#[cfg(unix)]
pub(super) fn platform_file_identity(metadata: &Metadata) -> Option<PlatformFileIdentity> {
    use std::os::unix::fs::MetadataExt as _;

    Some(PlatformFileIdentity::Unix {
        device: metadata.dev(),
        inode: metadata.ino(),
    })
}

#[cfg(windows)]
pub(super) fn platform_file_identity(metadata: &Metadata) -> Option<PlatformFileIdentity> {
    use std::os::windows::fs::MetadataExt as _;

    Some(PlatformFileIdentity::Windows {
        volume_serial: metadata.volume_serial_number()?,
        file_index: metadata.file_index()?,
    })
}

#[cfg(not(any(unix, windows)))]
pub(super) fn platform_file_identity(_metadata: &Metadata) -> Option<PlatformFileIdentity> {
    None
}

#[cfg(unix)]
pub(super) fn permission_identity(metadata: &Metadata) -> PermissionIdentity {
    use std::os::unix::fs::PermissionsExt as _;

    PermissionIdentity::UnixMode(metadata.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
pub(super) fn permission_identity(metadata: &Metadata) -> PermissionIdentity {
    PermissionIdentity::ReadOnly(metadata.permissions().readonly())
}

#[cfg(unix)]
fn permissions_are_executable(metadata: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn permissions_are_executable(_metadata: &Metadata) -> bool {
    true
}

#[cfg(unix)]
fn platform_change_identity(metadata: &Metadata) -> (i64, i64, i64, i64) {
    use std::os::unix::fs::MetadataExt as _;

    (
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    )
}

#[cfg(not(unix))]
fn platform_change_identity(metadata: &Metadata) -> (Option<std::time::SystemTime>, bool) {
    (metadata.modified().ok(), metadata.permissions().readonly())
}

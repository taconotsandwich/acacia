use std::{
    fs::{File, Metadata},
    io::{Read as _, Seek as _, SeekFrom},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

#[cfg(not(unix))]
use std::fs::OpenOptions;

#[cfg(unix)]
use std::{
    ffi::{CString, OsStr},
    os::{
        fd::{AsRawFd as _, FromRawFd as _},
        unix::{ffi::OsStrExt as _, fs::MetadataExt as _},
    },
};

use crate::workspace_artifacts::{resolve_workspace_path, validate_workspace_relative_path};

pub(crate) fn prepare_workspace_parent(root: &Path, relative_path: &str) -> Result<(), String> {
    validate_workspace_relative_path(relative_path)?;
    let relative = Path::new(relative_path);

    #[cfg(unix)]
    {
        let secure_root = root
            .canonicalize()
            .map_err(|error| format!("canonicalize workspace {}: {error}", root.display()))?;
        let (mut parent, _) = open_path_without_symlinks(
            &secure_root,
            libc::O_CLOEXEC | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_RDONLY,
            None,
            true,
        )
        .map_err(|error| format!("open workspace {}: {error}", root.display()))?;
        let mut components = relative.components().peekable();
        while let Some(component) = components.next() {
            if components.peek().is_none() {
                break;
            }
            let Component::Normal(name) = component else {
                return Err(format!(
                    "workspace artifact path is not canonical: {relative_path:?}"
                ));
            };
            let name = c_string(name)?;
            let flags = libc::O_CLOEXEC | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_RDONLY;
            parent = match open_at(&parent, &name, flags, None) {
                Ok(directory) => directory,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    mkdir_at(&parent, &name).map_err(|error| {
                        format!("create workspace artifact parent for {relative_path:?}: {error}")
                    })?;
                    open_at(&parent, &name, flags, None).map_err(|error| {
                        format!("open workspace artifact parent for {relative_path:?}: {error}")
                    })?
                }
                Err(error) => {
                    return Err(format!(
                        "open workspace artifact parent for {relative_path:?}: {error}"
                    ))
                }
            };
        }
        resolve_workspace_path(root, relative_path).map(|_| ())
    }

    #[cfg(not(unix))]
    {
        let path = resolve_workspace_path(root, relative_path)?;
        let parent = path
            .parent()
            .ok_or_else(|| format!("workspace artifact path has no parent: {relative_path:?}"))?;
        std::fs::create_dir_all(parent).map_err(|error| {
            format!(
                "create workspace artifact parent {}: {error}",
                parent.display()
            )
        })?;
        resolve_workspace_path(root, relative_path).map(|_| ())
    }
}

pub(crate) struct RetainedFile {
    file: File,
    path: PathBuf,
    #[cfg(unix)]
    bindings: Vec<DirectoryEntryBinding>,
}

impl RetainedFile {
    pub(crate) fn create(path: &Path) -> Result<Self, String> {
        #[cfg(unix)]
        {
            let secure_path = canonical_parent_entry(path)
                .map_err(|error| format!("resolve verifier log {}: {error}", path.display()))?;
            let (file, bindings) = open_path_without_symlinks(
                &secure_path,
                libc::O_CLOEXEC
                    | libc::O_CREAT
                    | libc::O_NOFOLLOW
                    | libc::O_NONBLOCK
                    | libc::O_RDWR
                    | libc::O_TRUNC,
                Some(0o666),
                false,
            )
            .map_err(|error| format!("create verifier log {}: {error}", path.display()))?;
            let retained = Self {
                file,
                path: path.to_path_buf(),
                bindings,
            };
            retained.require_regular_file("verifier log")?;
            Ok(retained)
        }

        #[cfg(not(unix))]
        {
            reject_existing_symlink(path, "verifier log")?;
            let file = OpenOptions::new()
                .create(true)
                .read(true)
                .truncate(true)
                .write(true)
                .open(path)
                .map_err(|error| format!("create verifier log {}: {error}", path.display()))?;
            let retained = Self {
                file,
                path: path.to_path_buf(),
            };
            retained.require_regular_file("verifier log")?;
            Ok(retained)
        }
    }

    pub(crate) fn open_workspace(root: &Path, relative_path: &str) -> Result<Self, String> {
        validate_workspace_relative_path(relative_path)?;
        let path = root.join(relative_path);

        #[cfg(unix)]
        {
            let secure_root = root
                .canonicalize()
                .map_err(|error| format!("canonicalize workspace {}: {error}", root.display()))?;
            let (mut parent, mut bindings) = open_path_without_symlinks(
                &secure_root,
                libc::O_CLOEXEC | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_RDONLY,
                None,
                true,
            )
            .map_err(|error| format!("open workspace {}: {error}", root.display()))?;
            let relative = Path::new(relative_path);
            let mut components = relative.components().peekable();
            while let Some(component) = components.next() {
                let Component::Normal(name) = component else {
                    return Err(format!(
                        "workspace artifact path is not canonical: {relative_path:?}"
                    ));
                };
                let name = c_string(name)?;
                let flags = if components.peek().is_some() {
                    libc::O_CLOEXEC | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_RDONLY
                } else {
                    libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_RDONLY
                };
                let opened = open_at(&parent, &name, flags, None).map_err(|error| {
                    if components.peek().is_some() {
                        format!(
                            "open workspace artifact directory {}: {error}",
                            path.display()
                        )
                    } else {
                        format!("open evidence artifact {}: {error}", path.display())
                    }
                })?;
                bindings.push(
                    DirectoryEntryBinding::capture(parent, name, &opened).map_err(|error| {
                        format!("inspect retained workspace path component: {error}")
                    })?,
                );
                parent = opened;
            }
            Ok(Self {
                file: parent,
                path,
                bindings,
            })
        }

        #[cfg(not(unix))]
        {
            resolve_workspace_path(root, relative_path)?;
            reject_existing_symlink(&path, "evidence artifact")?;
            let file = File::open(&path)
                .map_err(|error| format!("open evidence artifact {}: {error}", path.display()))?;
            Ok(Self { file, path })
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn try_clone(&self, description: &str) -> Result<File, String> {
        self.file
            .try_clone()
            .map_err(|error| format!("clone {description} {}: {error}", self.path.display()))
    }

    pub(crate) fn read_stable(&mut self, description: &str) -> Result<Vec<u8>, String> {
        self.require_regular_file(description)?;
        let before = FileSnapshot::capture(&self.file, &self.path, description)?;
        self.file.seek(SeekFrom::Start(0)).map_err(|error| {
            format!(
                "seek {description} {} before reading: {error}",
                self.path.display()
            )
        })?;
        let mut bytes = Vec::new();
        (&mut self.file)
            .take(before.length.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| format!("read {description} {}: {error}", self.path.display()))?;
        let after = FileSnapshot::capture(&self.file, &self.path, description)?;
        if before != after || bytes.len() as u64 != before.length {
            return Err(format!(
                "{description} changed while it was being read: {}",
                self.path.display()
            ));
        }
        self.require_same_path(&after, description)?;
        Ok(bytes)
    }

    pub(crate) fn metadata(&self, description: &str) -> Result<Metadata, String> {
        self.file
            .metadata()
            .map_err(|error| format!("inspect {description} {}: {error}", self.path.display()))
    }

    fn require_regular_file(&self, description: &str) -> Result<(), String> {
        let metadata = self.metadata(description)?;
        if metadata.is_file() {
            Ok(())
        } else {
            Err(format!(
                "{description} is not a regular file: {}",
                self.path.display()
            ))
        }
    }

    fn require_same_path(&self, expected: &FileSnapshot, description: &str) -> Result<(), String> {
        #[cfg(unix)]
        {
            for binding in &self.bindings {
                binding.verify(description, &self.path)?;
            }
            let final_binding = self.bindings.last().ok_or_else(|| {
                format!(
                    "{description} has no retained path binding: {}",
                    self.path.display()
                )
            })?;
            if final_binding.device != expected.device || final_binding.inode != expected.inode {
                return Err(format!(
                    "{description} handle changed identity while being read: {}",
                    self.path.display()
                ));
            }
            Ok(())
        }

        #[cfg(not(unix))]
        {
            let metadata = std::fs::symlink_metadata(&self.path).map_err(|error| {
                format!("reinspect {description} {}: {error}", self.path.display())
            })?;
            if metadata.file_type().is_symlink()
                || FileSnapshot::from_metadata(&metadata) != *expected
            {
                return Err(format!(
                    "{description} path was replaced while retaining the original file: {}",
                    self.path.display()
                ));
            }
            Ok(())
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
struct FileSnapshot {
    length: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    change_seconds: i64,
    #[cfg(unix)]
    change_nanoseconds: i64,
}

impl FileSnapshot {
    fn capture(file: &File, path: &Path, description: &str) -> Result<Self, String> {
        let metadata = file
            .metadata()
            .map_err(|error| format!("inspect {description} {}: {error}", path.display()))?;
        Ok(Self::from_metadata(&metadata))
    }

    fn from_metadata(metadata: &Metadata) -> Self {
        Self {
            length: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
            #[cfg(unix)]
            change_seconds: metadata.ctime(),
            #[cfg(unix)]
            change_nanoseconds: metadata.ctime_nsec(),
        }
    }
}

#[cfg(unix)]
struct DirectoryEntryBinding {
    parent: File,
    entry_name: CString,
    device: u64,
    inode: u64,
}

#[cfg(unix)]
impl DirectoryEntryBinding {
    fn capture(parent: File, entry_name: CString, opened: &File) -> std::io::Result<Self> {
        let metadata = opened.metadata()?;
        Ok(Self {
            parent,
            entry_name,
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }

    #[cfg_attr(target_os = "linux", allow(clippy::unnecessary_cast))]
    fn verify(&self, description: &str, path: &Path) -> Result<(), String> {
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        let result = unsafe {
            libc::fstatat(
                self.parent.as_raw_fd(),
                self.entry_name.as_ptr(),
                stat.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if result == -1 {
            return Err(format!(
                "reinspect {description} {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        let stat = unsafe { stat.assume_init() };
        if stat.st_dev as u64 == self.device && stat.st_ino == self.inode {
            Ok(())
        } else {
            Err(format!(
                "{description} path was replaced while retaining the original file: {}",
                path.display()
            ))
        }
    }
}

#[cfg(unix)]
fn canonical_parent_entry(path: &Path) -> std::io::Result<PathBuf> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let entry_name = path.file_name().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("path has no file name: {}", path.display()),
        )
    })?;
    Ok(parent.canonicalize()?.join(entry_name))
}

#[cfg(unix)]
fn open_path_without_symlinks(
    path: &Path,
    final_flags: libc::c_int,
    mode: Option<libc::mode_t>,
    allow_root: bool,
) -> std::io::Result<(File, Vec<DirectoryEntryBinding>)> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut names = Vec::new();
    for component in absolute.components() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(name) => names.push(c_string_io(name)?),
            Component::ParentDir => names.push(c_string_io(OsStr::new(".."))?),
            Component::Prefix(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("unsupported Unix path prefix: {}", path.display()),
                ))
            }
        }
    }
    let mut current = open_directory(Path::new("/"))?;
    let mut bindings = Vec::new();
    if names.is_empty() {
        if allow_root {
            return Ok((current, bindings));
        }
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("path has no file name: {}", path.display()),
        ));
    }
    let last = names.len() - 1;
    for (index, name) in names.into_iter().enumerate() {
        let (flags, entry_mode) = if index == last {
            (final_flags, mode)
        } else {
            (
                libc::O_CLOEXEC | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_RDONLY,
                None,
            )
        };
        let opened = open_at(&current, &name, flags, entry_mode)?;
        bindings.push(DirectoryEntryBinding::capture(current, name, &opened)?);
        current = opened;
    }
    Ok((current, bindings))
}

#[cfg(unix)]
fn open_directory(path: &Path) -> std::io::Result<File> {
    let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("path contains a NUL byte: {}", path.display()),
        )
    })?;
    let descriptor = unsafe {
        libc::open(
            path.as_ptr(),
            libc::O_CLOEXEC | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_RDONLY,
        )
    };
    descriptor_result(descriptor)
}

#[cfg(unix)]
fn open_at(
    parent: &File,
    name: &CString,
    flags: libc::c_int,
    mode: Option<libc::mode_t>,
) -> std::io::Result<File> {
    let descriptor = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags,
            libc::c_uint::from(mode.unwrap_or(0)),
        )
    };
    descriptor_result(descriptor)
}

#[cfg(unix)]
fn mkdir_at(parent: &File, name: &CString) -> std::io::Result<()> {
    let result = unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o755) };
    if result == -1 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(unix)]
fn descriptor_result(descriptor: libc::c_int) -> std::io::Result<File> {
    if descriptor == -1 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(descriptor) })
    }
}

#[cfg(unix)]
fn c_string(name: &OsStr) -> Result<CString, String> {
    CString::new(name.as_bytes())
        .map_err(|_| format!("path component contains a NUL byte: {name:?}"))
}

#[cfg(unix)]
fn c_string_io(name: &OsStr) -> std::io::Result<CString> {
    c_string(name).map_err(|reason| std::io::Error::new(std::io::ErrorKind::InvalidInput, reason))
}

#[cfg(not(unix))]
fn reject_existing_symlink(path: &Path, description: &str) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(format!(
            "{description} path is a symbolic link: {}",
            path.display()
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "inspect {description} path {}: {error}",
            path.display()
        )),
    }
}

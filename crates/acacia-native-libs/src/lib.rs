//! Pinned native library discovery, ELF/Mach-O dependency closure, and staging.
#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsStr,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read as _, Seek as _, SeekFrom, Write as _},
    path::{Path, PathBuf},
};

const MAX_BINARY_BYTES: u64 = 512 * 1024 * 1024;
const COPY_BUFFER_BYTES: usize = 64 * 1024;

/// A resolved non-OS shared library to stage under `name`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeLibrary {
    pub source: PathBuf,
    pub name: String,
}

/// Failure from discovering, reading, or staging pinned native libraries.
#[derive(Debug)]
pub enum NativeLibraryError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    TooLarge {
        path: PathBuf,
        byte_length: u64,
        max_byte_length: u64,
    },
    Parse {
        path: PathBuf,
        reason: String,
    },
    UniversalBinary {
        path: PathBuf,
    },
    InvalidLibraryName {
        loader: PathBuf,
        name: String,
    },
    Conflict {
        name: String,
        existing: PathBuf,
        incoming: PathBuf,
    },
    DestinationSymlink {
        destination: PathBuf,
    },
    DestinationNotFile {
        destination: PathBuf,
    },
    DestinationContentDiffers {
        source: PathBuf,
        destination: PathBuf,
    },
}

impl fmt::Display for NativeLibraryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::TooLarge {
                path,
                byte_length,
                max_byte_length,
            } => write!(
                formatter,
                "{} is {byte_length} bytes, exceeding the {max_byte_length}-byte limit",
                path.display()
            ),
            Self::Parse { path, reason } => write!(formatter, "parse {}: {reason}", path.display()),
            Self::UniversalBinary { path } => {
                write!(
                    formatter,
                    "{} is a universal binary, which is not bundled",
                    path.display()
                )
            }
            Self::InvalidLibraryName { loader, name } => {
                write!(
                    formatter,
                    "{} references invalid library name `{name}`",
                    loader.display()
                )
            }
            Self::Conflict {
                name,
                existing,
                incoming,
            } => write!(
                formatter,
                "two native libraries are named {name}: {} and {}",
                existing.display(),
                incoming.display()
            ),
            Self::DestinationSymlink { destination } => {
                write!(formatter, "{} is a symbolic link", destination.display())
            }
            Self::DestinationNotFile { destination } => {
                write!(formatter, "{} exists and is not a regular file", destination.display())
            }
            Self::DestinationContentDiffers { source, destination } => write!(
                formatter,
                "{} already exists with content differing from {}",
                destination.display(),
                source.display()
            ),
        }
    }
}

impl std::error::Error for NativeLibraryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

enum BinaryKind {
    Elf,
    Macho,
}

/// Folders of pinned tool prefixes, those carrying `share/licenses`, found through `library_path`.
pub fn pinned_library_dirs(library_path: Option<&OsStr>) -> Vec<PathBuf> {
    let Some(library_path) = library_path else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for dir in env::split_paths(library_path) {
        let has_licenses = dir
            .parent()
            .is_some_and(|prefix| prefix.join("share/licenses").is_dir());
        if dir.is_absolute() && has_licenses && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Collects the transitive non-OS shared libraries that `tools` need from `search_dirs`.
/// Libraries absent from `search_dirs` belong to the operating system.
pub fn needed_libraries(tools: &[PathBuf], search_dirs: &[PathBuf]) -> Result<Vec<NativeLibrary>, NativeLibraryError> {
    if search_dirs.is_empty() || tools.is_empty() {
        return Ok(Vec::new());
    }
    let mut resolved: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut visited: BTreeSet<PathBuf> = BTreeSet::new();
    let mut pending: Vec<PathBuf> = tools.to_vec();
    while let Some(file_path) = pending.pop() {
        if !visited.insert(file_path.clone()) {
            continue;
        }
        for dep in read_binary_dependencies(&file_path)? {
            let Some(name) = dependency_file_name(&dep) else {
                continue;
            };
            let Some(candidate) = find_in_search_dirs(&name, search_dirs) else {
                continue;
            };
            let canonical = fs::canonicalize(&candidate).map_err(|source| NativeLibraryError::Io {
                path: candidate,
                source,
            })?;
            match resolved.get(&name) {
                Some(existing) if *existing != canonical => {
                    return Err(NativeLibraryError::Conflict {
                        name,
                        existing: existing.clone(),
                        incoming: canonical,
                    });
                }
                Some(_) => {}
                None => {
                    resolved.insert(name, canonical.clone());
                    pending.push(canonical);
                }
            }
        }
    }
    Ok(resolved
        .into_iter()
        .map(|(name, source)| NativeLibrary { source, name })
        .collect())
}

/// Copies `libs` as real regular files into `lib_dir`, skipping files already staged
/// with identical bytes and refusing symbolic links or differing existing files.
pub fn stage_libraries(libs: &[NativeLibrary], lib_dir: &Path) -> Result<(), NativeLibraryError> {
    if libs.is_empty() {
        return Ok(());
    }
    let mut planned: BTreeMap<&str, &PathBuf> = BTreeMap::new();
    for lib in libs {
        if !is_plain_library_name(&lib.name) {
            return Err(NativeLibraryError::InvalidLibraryName {
                loader: lib.source.clone(),
                name: lib.name.clone(),
            });
        }
        if let Some(existing) = planned.insert(lib.name.as_str(), &lib.source)
            && existing != &lib.source
        {
            return Err(NativeLibraryError::Conflict {
                name: lib.name.clone(),
                existing: existing.clone(),
                incoming: lib.source.clone(),
            });
        }
    }
    ensure_destination_dir(lib_dir)?;
    for (name, source_path) in planned {
        stage_one_library(source_path, &lib_dir.join(name))?;
    }
    Ok(())
}

fn read_binary_dependencies(path: &Path) -> Result<Vec<String>, NativeLibraryError> {
    let mut file = File::open(path).map_err(|source| NativeLibraryError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut head = [0_u8; 16];
    match file.read_exact(&mut head) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(Vec::new()),
        Err(source) => {
            return Err(NativeLibraryError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    }
    let kind = match goblin::peek_bytes(&head) {
        Ok(goblin::Hint::Elf(_)) => BinaryKind::Elf,
        Ok(goblin::Hint::Mach(_)) => BinaryKind::Macho,
        Ok(goblin::Hint::MachFat(_)) => {
            return Err(NativeLibraryError::UniversalBinary {
                path: path.to_path_buf(),
            });
        }
        _ => return Ok(Vec::new()),
    };
    let byte_length = file
        .metadata()
        .map_err(|source| NativeLibraryError::Io {
            path: path.to_path_buf(),
            source,
        })?
        .len();
    if byte_length > MAX_BINARY_BYTES {
        return Err(NativeLibraryError::TooLarge {
            path: path.to_path_buf(),
            byte_length,
            max_byte_length: MAX_BINARY_BYTES,
        });
    }
    file.seek(SeekFrom::Start(0)).map_err(|source| NativeLibraryError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let capacity = usize::try_from(byte_length).unwrap_or(0);
    let mut bytes = Vec::with_capacity(capacity);
    file.take(MAX_BINARY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| NativeLibraryError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    if bytes.len() as u64 > MAX_BINARY_BYTES {
        return Err(NativeLibraryError::TooLarge {
            path: path.to_path_buf(),
            byte_length: bytes.len() as u64,
            max_byte_length: MAX_BINARY_BYTES,
        });
    }
    match kind {
        BinaryKind::Elf => {
            let elf = goblin::elf::Elf::parse(&bytes).map_err(|err| NativeLibraryError::Parse {
                path: path.to_path_buf(),
                reason: err.to_string(),
            })?;
            Ok(elf.libraries.into_iter().map(str::to_owned).collect())
        }
        BinaryKind::Macho => match goblin::mach::Mach::parse(&bytes) {
            Ok(goblin::mach::Mach::Binary(macho)) => {
                // Entry 0 in goblin's Mach-O libs list is the binary's own install name.
                Ok(macho.libs.into_iter().skip(1).map(str::to_owned).collect())
            }
            Ok(goblin::mach::Mach::Fat(_)) => Err(NativeLibraryError::UniversalBinary {
                path: path.to_path_buf(),
            }),
            Err(err) => Err(NativeLibraryError::Parse {
                path: path.to_path_buf(),
                reason: err.to_string(),
            }),
        },
    }
}

fn dependency_file_name(dep: &str) -> Option<String> {
    if dep.starts_with("/usr/lib/") || dep.starts_with("/System/") {
        return None;
    }
    if is_plain_library_name(dep) {
        return Some(dep.to_owned());
    }
    let tail = dep
        .strip_prefix("@rpath/")
        .or_else(|| dep.strip_prefix("@loader_path/"))
        .or_else(|| dep.strip_prefix("@executable_path/"))
        .or_else(|| {
            Path::new(dep)
                .is_absolute()
                .then(|| Path::new(dep).file_name().and_then(|name| name.to_str()))
                .flatten()
        })?;
    is_plain_library_name(tail).then(|| tail.to_owned())
}

fn find_in_search_dirs(name: &str, search_dirs: &[PathBuf]) -> Option<PathBuf> {
    search_dirs
        .iter()
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn is_plain_library_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && name != "."
        && name != ".."
        && Path::new(name).file_name() == Some(OsStr::new(name))
}

fn ensure_destination_dir(lib_dir: &Path) -> Result<(), NativeLibraryError> {
    match fs::symlink_metadata(lib_dir) {
        Ok(meta) if meta.file_type().is_symlink() => Err(NativeLibraryError::DestinationSymlink {
            destination: lib_dir.to_path_buf(),
        }),
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(NativeLibraryError::Io {
            path: lib_dir.to_path_buf(),
            source: io::Error::new(io::ErrorKind::AlreadyExists, "destination path is not a directory"),
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(lib_dir).map_err(|source| NativeLibraryError::Io {
                path: lib_dir.to_path_buf(),
                source,
            })
        }
        Err(source) => Err(NativeLibraryError::Io {
            path: lib_dir.to_path_buf(),
            source,
        }),
    }
}

fn stage_one_library(source_path: &Path, destination: &Path) -> Result<(), NativeLibraryError> {
    match fs::symlink_metadata(destination) {
        Ok(existing) => {
            if existing.file_type().is_symlink() {
                return Err(NativeLibraryError::DestinationSymlink {
                    destination: destination.to_path_buf(),
                });
            }
            if !existing.is_file() {
                return Err(NativeLibraryError::DestinationNotFile {
                    destination: destination.to_path_buf(),
                });
            }
            if files_match(source_path, destination)? {
                return Ok(());
            }
            return Err(NativeLibraryError::DestinationContentDiffers {
                source: source_path.to_path_buf(),
                destination: destination.to_path_buf(),
            });
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(NativeLibraryError::Io {
                path: destination.to_path_buf(),
                source,
            });
        }
    }

    let mut source_file = File::open(source_path).map_err(|source| NativeLibraryError::Io {
        path: source_path.to_path_buf(),
        source,
    })?;
    let permissions = source_file
        .metadata()
        .map_err(|source| NativeLibraryError::Io {
            path: source_path.to_path_buf(),
            source,
        })?
        .permissions();
    let mut dest_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|source| NativeLibraryError::Io {
            path: destination.to_path_buf(),
            source,
        })?;
    let mut buffer = [0_u8; COPY_BUFFER_BYTES];
    loop {
        let read = source_file.read(&mut buffer).map_err(|source| NativeLibraryError::Io {
            path: source_path.to_path_buf(),
            source,
        })?;
        if read == 0 {
            break;
        }
        dest_file
            .write_all(&buffer[..read])
            .map_err(|source| NativeLibraryError::Io {
                path: destination.to_path_buf(),
                source,
            })?;
    }
    dest_file
        .set_permissions(permissions)
        .map_err(|source| NativeLibraryError::Io {
            path: destination.to_path_buf(),
            source,
        })?;
    dest_file.sync_all().map_err(|source| NativeLibraryError::Io {
        path: destination.to_path_buf(),
        source,
    })?;
    Ok(())
}

fn files_match(source_path: &Path, destination: &Path) -> Result<bool, NativeLibraryError> {
    let mut left = File::open(source_path).map_err(|source| NativeLibraryError::Io {
        path: source_path.to_path_buf(),
        source,
    })?;
    let mut right = File::open(destination).map_err(|source| NativeLibraryError::Io {
        path: destination.to_path_buf(),
        source,
    })?;
    let left_len = left
        .metadata()
        .map_err(|source| NativeLibraryError::Io {
            path: source_path.to_path_buf(),
            source,
        })?
        .len();
    let right_len = right
        .metadata()
        .map_err(|source| NativeLibraryError::Io {
            path: destination.to_path_buf(),
            source,
        })?
        .len();
    if left_len != right_len {
        return Ok(false);
    }
    let mut left_buf = [0_u8; COPY_BUFFER_BYTES];
    let mut right_buf = [0_u8; COPY_BUFFER_BYTES];
    loop {
        let left_read = left.read(&mut left_buf).map_err(|source| NativeLibraryError::Io {
            path: source_path.to_path_buf(),
            source,
        })?;
        if left_read == 0 {
            let mut extra = [0_u8; 1];
            let right_read = right.read(&mut extra).map_err(|source| NativeLibraryError::Io {
                path: destination.to_path_buf(),
                source,
            })?;
            return Ok(right_read == 0);
        }
        if let Err(error) = right.read_exact(&mut right_buf[..left_read]) {
            if error.kind() == io::ErrorKind::UnexpectedEof {
                return Ok(false);
            }
            return Err(NativeLibraryError::Io {
                path: destination.to_path_buf(),
                source: error,
            });
        }
        if left_buf[..left_read] != right_buf[..left_read] {
            return Ok(false);
        }
    }
}

#[cfg(test)]
#[path = "tests/lib.rs"]
mod tests;

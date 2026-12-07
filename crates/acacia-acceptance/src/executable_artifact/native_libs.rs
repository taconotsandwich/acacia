use std::{
    collections::BTreeSet,
    env,
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read as _, Seek as _, SeekFrom},
    path::{Path, PathBuf},
};

use acacia_paths::install::InstallLayout;

use super::capture::{MAX_SHIPPED_EXECUTABLE_BYTES, capture_library};
use super::copy_file_create_new;
use super::error::{ExecutableArtifactError, ExecutableHostError};
use super::host_destination::{ensure_host_subdirectory, prepare_host_destination, validate_hosted_path};

/// Directories that hold pinned native shared libraries for `source_executable`:
/// the `lib` folder of an installed bundle holding `source_executable`, plus
/// any absolute `LD_LIBRARY_PATH` entry whose parent carries `share/licenses`.
pub(in crate::executable_artifact) fn native_search_dirs(
    source_executable: &Path,
    library_path: Option<&OsStr>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(InstallLayout::Bundle(bundle)) = InstallLayout::of_executable(source_executable) {
        let libs_dir = bundle.native_libs_dir();
        if libs_dir.is_dir() {
            dirs.push(libs_dir);
        }
    }
    if let Some(library_path) = library_path {
        for dir in env::split_paths(library_path) {
            let has_licenses = dir
                .parent()
                .is_some_and(|prefix| prefix.join("share/licenses").is_dir());
            if dir.is_absolute() && has_licenses && !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

/// Transitive shared libraries that `executable_file` needs from `search_dirs`.
/// Libraries absent from `search_dirs` belong to the operating system.
pub(in crate::executable_artifact) fn collect_native_libs(
    executable_file: &mut File,
    search_dirs: &[PathBuf],
) -> io::Result<Vec<(String, PathBuf)>> {
    if search_dirs.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen = BTreeSet::new();
    let mut libs = Vec::new();
    let mut pending = read_elf_needed(executable_file)?;
    while let Some(name) = pending.pop() {
        if !is_plain_library_name(&name) || !seen.insert(name.clone()) {
            continue;
        }
        let Some(candidate) = search_dirs
            .iter()
            .map(|dir| dir.join(&name))
            .find(|path| path.is_file())
        else {
            continue;
        };
        let canonical = fs::canonicalize(&candidate)?;
        let mut library_file = File::open(&canonical)?;
        pending.extend(read_elf_needed(&mut library_file)?);
        libs.push((name, canonical));
    }
    libs.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(libs)
}

/// Copies `libs` as real files into `libs_dir` under `prefix_root`, skipping
/// entries already staged with identical bytes and permissions.
pub(in crate::executable_artifact) fn stage_native_libs(
    role: super::ExecutableRole,
    prefix_root: &Path,
    libs_dir: &Path,
    libs: &[(String, PathBuf)],
) -> Result<(), ExecutableArtifactError> {
    if libs.is_empty() {
        return Ok(());
    }
    ensure_host_subdirectory(prefix_root, libs_dir)
        .map_err(|source| ExecutableArtifactError::HostIsolation { role, source })?;
    for (name, source_path) in libs {
        let mut captured =
            capture_library(source_path.clone(), MAX_SHIPPED_EXECUTABLE_BYTES).map_err(|err| err.with_role(role))?;
        let destination = libs_dir.join(name);
        match fs::symlink_metadata(&destination) {
            Ok(existing) => {
                if existing.file_type().is_symlink() || !existing.is_file() {
                    return Err(ExecutableArtifactError::HostIsolation {
                        role,
                        source: ExecutableHostError::DestinationExists { destination },
                    });
                }
                let hosted = capture_library(destination.clone(), MAX_SHIPPED_EXECUTABLE_BYTES)
                    .map_err(|err| err.with_role(role))?;
                if hosted.identity.same_artifact_content(&captured.identity) {
                    continue;
                }
                return Err(ExecutableArtifactError::HostIsolation {
                    role,
                    source: ExecutableHostError::DestinationExists { destination },
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(ExecutableArtifactError::HostIsolation {
                    role,
                    source: ExecutableHostError::DestinationMetadata { destination, source },
                });
            }
        }
        let prepared = prepare_host_destination(libs_dir, &destination)
            .map_err(|source| ExecutableArtifactError::HostIsolation { role, source })?;
        let pending =
            copy_file_create_new(&mut captured, prepared).map_err(|source| ExecutableArtifactError::Copy {
                role,
                source_path: source_path.clone(),
                destination: destination.clone(),
                source,
            })?;
        let readback = pending.required_artifact(role);
        if !readback.identity.same_artifact_content(&captured.identity) {
            return Err(ExecutableArtifactError::Copy {
                role,
                source_path: source_path.clone(),
                destination,
                source: io::Error::new(io::ErrorKind::InvalidData, "staged native library readback mismatch"),
            });
        }
        validate_hosted_path(&pending.prepared, &pending.hosted)
            .map_err(|source| ExecutableArtifactError::HostIsolation { role, source })?;
        pending.commit();
    }
    Ok(())
}

fn is_plain_library_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && name != "."
        && name != ".."
        && Path::new(name).file_name() == Some(OsStr::new(name))
}

pub(in crate::executable_artifact) fn read_elf_needed(file: &mut File) -> io::Result<Vec<String>> {
    file.seek(SeekFrom::Start(0))?;
    let mut head = [0_u8; 16];
    match file.read_exact(&mut head) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(Vec::new()),
        Err(error) => return Err(error),
    }
    if !matches!(goblin::peek_bytes(&head), Ok(goblin::Hint::Elf(_))) {
        return Ok(Vec::new());
    }
    let byte_length = file.metadata()?.len();
    if byte_length > MAX_SHIPPED_EXECUTABLE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "ELF binary exceeds size limit",
        ));
    }
    file.seek(SeekFrom::Start(0))?;
    let capacity = usize::try_from(byte_length)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "ELF binary size overflows usize"))?;
    let mut bytes = Vec::with_capacity(capacity);
    file.take(MAX_SHIPPED_EXECUTABLE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SHIPPED_EXECUTABLE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "ELF binary exceeds size limit",
        ));
    }
    let elf = goblin::elf::Elf::parse(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(elf.libraries.into_iter().map(str::to_owned).collect())
}

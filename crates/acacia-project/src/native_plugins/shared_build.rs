use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    process::Command,
    time::{Instant, SystemTime},
};

use acacia_file_lock::{FileLock, TryLockError};
use serde::Serialize;

use super::{EngineSource, play_image::PlayImageBuildError};

/// Keyed directories kept by pruning, counting the one being selected.
const RETAINED: usize = 3;
/// Touched on every selection; its modification time orders keys by last use.
const LAST_USE: &str = "acacia-last-use";
/// Every build holds this shared from selection until it drops its directory.
/// It sits beside the keyed directories and is never removed, so every process
/// always locks the same file.
const LOCK: &str = ".lock";

/// One engine and toolchain's Cargo build directory, kept from pruning while
/// a build holds it.
pub struct SharedBuildDir {
    path: PathBuf,
    _lock: FileLock,
}

impl SharedBuildDir {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[derive(Clone, Serialize)]
struct Toolchain {
    selection: Option<OsString>,
    rustc: String,
    cargo: String,
    host: String,
}

pub fn directory(
    engine: &EngineSource,
    working_dir: &Path,
    target: Option<&str>,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<SharedBuildDir, PlayImageBuildError> {
    let toolchain = toolchain(engine, working_dir, deadline, should_cancel)?;
    let paths = acacia_paths::AcaciaPaths::discover()?;
    select(
        &paths.native_build_cache_dir(),
        &key(engine, &toolchain, target)?,
        deadline,
        should_cancel,
    )
}

/// The directory for the plugins of one project, built against the engine this
/// tool runs from. Plugins are workspace members, which Cargo names by their
/// path inside the workspace, so two projects with a plugin at the same path
/// would share and keep rebuilding each other's units: each project gets its
/// own folder inside the shared directory, which is pruned with it.
pub(super) fn plugin_directory(
    project_dir: &Path,
    target: Option<&str>,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<SharedBuildDir, PlayImageBuildError> {
    let root = EngineSource::editor_root()?;
    let engine = EngineSource {
        identity: acacia_engine_identity::capture::from_source(&root)?,
        root,
    };
    let shared = directory(&engine, project_dir, target, deadline, should_cancel)?;
    shared.for_project(project_dir)
}

impl SharedBuildDir {
    fn for_project(self, project_dir: &Path) -> Result<Self, PlayImageBuildError> {
        let project = project_dir.canonicalize()?;
        let path = self
            .path
            .join(acacia_asset::hash_bytes(project.as_os_str().as_encoded_bytes()).as_str());
        std::fs::create_dir_all(&path).map_err(|source| PlayImageBuildError::CreateSharedBuildDir {
            path: path.clone(),
            source,
        })?;
        Ok(Self {
            path,
            _lock: self._lock,
        })
    }
}

/// Select the directory for `key` below `cache` and hold it until the result
/// drops. Other keys beyond the newest few are removed first, but only while no
/// build in any process holds a directory.
pub(super) fn select(
    cache: &Path,
    key: &str,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<SharedBuildDir, PlayImageBuildError> {
    std::fs::create_dir_all(cache).map_err(|source| PlayImageBuildError::CreateSharedBuildDir {
        path: cache.to_path_buf(),
        source,
    })?;
    let lock = cache.join(LOCK);
    match FileLock::try_lock(open(&lock)?) {
        Ok(_exclusive) => prune(cache, key),
        Err(TryLockError::WouldBlock(_)) => {}
        Err(TryLockError::IO(source)) => {
            return Err(PlayImageBuildError::LockSharedBuildDir { path: lock, source });
        }
    }
    let lock = acacia_process_supervisor::lock_file_shared(
        open(&lock)?,
        "lock shared native builds",
        deadline,
        should_cancel,
    )?;
    let path = cache.join(key);
    std::fs::create_dir_all(&path)
        .and_then(|()| {
            OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(path.join(LAST_USE))
        })
        .and_then(|stamp| stamp.set_modified(SystemTime::now()))
        .map_err(|source| PlayImageBuildError::MarkSharedBuildDirUsed {
            path: path.clone(),
            source,
        })?;
    Ok(SharedBuildDir { path, _lock: lock })
}

fn open(path: &Path) -> Result<File, PlayImageBuildError> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|source| PlayImageBuildError::OpenSharedBuildLock {
            path: path.to_path_buf(),
            source,
        })
}

/// Remove the least recently used keyed directories beyond [`RETAINED`]. The
/// caller holds the lock exclusively. Failures leave a directory for the next
/// selection and never fail this build.
fn prune(cache: &Path, selected: &str) {
    let entries = match std::fs::read_dir(cache) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!("list shared native builds {}: {error}", cache.display());
            return;
        }
    };
    let mut others = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name != selected && is_key(name))
                && entry.file_type().is_ok_and(|kind| kind.is_dir())
        })
        .map(|entry| (last_use(&entry.path()), entry.path()))
        .collect::<Vec<_>>();
    others.sort_by(|left, right| right.cmp(left));
    for (_, path) in others.into_iter().skip(RETAINED - 1) {
        if let Err(error) = std::fs::remove_dir_all(&path) {
            tracing::warn!("prune shared native build {}: {error}", path.display());
        }
    }
}

fn is_key(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn last_use(directory: &Path) -> SystemTime {
    std::fs::metadata(directory.join(LAST_USE))
        .and_then(|metadata| metadata.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn toolchain(
    engine: &EngineSource,
    working_dir: &Path,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Toolchain, PlayImageBuildError> {
    let (rustc, selection) = version(("RUSTC", "rustc", "-vV"), engine, working_dir, deadline, should_cancel)?;
    let (cargo, _) = version(
        ("CARGO", "cargo", "--version"),
        engine,
        working_dir,
        deadline,
        should_cancel,
    )?;
    let host = rustc
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .filter(|host| !host.is_empty())
        .ok_or(PlayImageBuildError::MissingCompilerHostTarget)?
        .to_owned();
    Ok(Toolchain {
        selection,
        rustc,
        cargo,
        host,
    })
}

/// A Git checkout keeps one directory across commits: checkouts and edits
/// stamp the files they write, so Cargo's fingerprints see every change, and
/// the identity reaches the build through its environment. Exported sources
/// are copied with their original modification times, which Cargo cannot
/// tell apart, so their identity stays in the key.
fn key(engine: &EngineSource, toolchain: &Toolchain, target: Option<&str>) -> Result<String, PlayImageBuildError> {
    let source = engine.root.canonicalize()?;
    let stamp = (!source.join(".git").exists()).then_some(&engine.identity);
    let encoded = serde_json::to_vec(&(stamp, &source, toolchain, target.unwrap_or(&toolchain.host)))?;
    Ok(acacia_asset::hash_bytes(&encoded).to_string())
}

fn version(
    program: (&'static str, &'static str, &'static str),
    engine: &EngineSource,
    working_dir: &Path,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(String, Option<OsString>), PlayImageBuildError> {
    let (variable, fallback, flag) = program;
    let mut command = Command::new(std::env::var_os(variable).unwrap_or_else(|| fallback.into()));
    command.arg(flag).current_dir(working_dir);
    acacia_engine_identity::toolchain::pin(&mut command, &engine.root)?;
    let selection = command
        .get_envs()
        .find(|(name, _)| *name == "RUSTUP_TOOLCHAIN")
        .and_then(|(_, value)| value.map(OsString::from))
        .or_else(|| std::env::var_os("RUSTUP_TOOLCHAIN"));
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        &format!("identify {fallback} for shared native builds"),
        deadline,
        should_cancel,
        &[],
    )?;
    if !output.status.success() {
        return Err(PlayImageBuildError::ToolchainVersionNonZeroExit {
            program: fallback,
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    let version = String::from_utf8(output.stdout)?;
    Ok((version, selection))
}

#[cfg(test)]
#[path = "../tests/native_plugins/shared_build.rs"]
mod tests;

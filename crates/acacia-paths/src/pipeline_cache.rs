use acacia_file_lock::{FileLock, TryLockError};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

pub const MAX_PIPELINE_CACHE_BYTES: usize = 32 * 1024 * 1024;
const DIRECTORY_BYTES: u64 = 128 * 1024 * 1024;
const DIRECTORY_FILES: usize = 64;
const HEADER: usize = 80;
const MAGIC: &[u8; 8] = b"ACAPC000";
const DIRECTORY_ENV: &str = "ACACIA_PIPELINE_CACHE_DIR";

pub struct DiskPipelineCache {
    path: PathBuf,
    key: [u8; 32],
}

impl DiskPipelineCache {
    pub fn for_device(backend: &str, device: &[u8]) -> Option<Self> {
        static APP: OnceLock<Option<[u8; 24]>> = OnceLock::new();
        let app = APP.get_or_init(running_executable_identity).as_ref()?;
        Some(Self::at(&directory()?, app, backend, device))
    }

    pub fn at(directory: &Path, app_version: &[u8], backend: &str, device: &[u8]) -> Self {
        let mut hash = Sha256::new();
        for part in [app_version, backend.as_bytes(), device] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        }
        let key: [u8; 32] = hash.finalize().into();
        let name: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
        Self {
            path: directory.join(format!("{name}.cache")),
            key,
        }
    }

    /// The saved payload, or `None` when there is no valid one.
    ///
    /// The shared lock tells a save that this file is open, since Windows
    /// cannot replace an open file. A load does not wait for it: every process
    /// of the user shares the lock, and one that a busy disk stalls must not
    /// hold up the start of the others. While another process saves, the file
    /// is the old record or the new one, each complete.
    pub fn load(&self) -> io::Result<Option<Vec<u8>>> {
        let lock = match File::open(self.path.parent().expect("cache has parent").join(".lock")) {
            Ok(file) => match FileLock::try_lock_shared(file) {
                Ok(lock) => Some(lock),
                Err(TryLockError::WouldBlock(_)) => None,
                Err(TryLockError::IO(error)) => return Err(error),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if file.metadata()?.len() > (MAX_PIPELINE_CACHE_BYTES + HEADER) as u64 {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        file.take((MAX_PIPELINE_CACHE_BYTES + HEADER + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() < HEADER
            || bytes.len() > MAX_PIPELINE_CACHE_BYTES + HEADER
            || &bytes[..8] != MAGIC
            || bytes[8..40] != self.key
        {
            return Ok(None);
        }
        let length = u64::from_le_bytes(bytes[40..48].try_into().expect("fixed slice"));
        let payload = &bytes[HEADER..];
        if length != payload.len() as u64 || payload.is_empty() || Sha256::digest(payload)[..] != bytes[48..HEADER] {
            return Ok(None);
        }
        drop(lock);
        Ok(Some(payload.to_vec()))
    }

    /// Replaces the saved payload. Fails with [`io::ErrorKind::WouldBlock`],
    /// without waiting, while another process loads or saves.
    pub fn save(&self, payload: &[u8]) -> io::Result<()> {
        if payload.is_empty() || payload.len() > MAX_PIPELINE_CACHE_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "pipeline cache size limit"));
        }
        let directory = self.path.parent().expect("cache has parent");
        fs::create_dir_all(directory)?;
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(directory.join(".lock"))?;
        let _lock = FileLock::try_lock(lock).map_err(|error| match error {
            TryLockError::WouldBlock(_) => io::ErrorKind::WouldBlock.into(),
            TryLockError::IO(error) => error,
        })?;
        self.prune((payload.len() + HEADER) as u64)?;
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(MAGIC)?;
        temporary.write_all(&self.key)?;
        temporary.write_all(&(payload.len() as u64).to_le_bytes())?;
        temporary.write_all(&Sha256::digest(payload))?;
        temporary.write_all(payload)?;
        // Atomic rename within the same directory prevents partial reads, and
        // load() verifies MAGIC, key, length, and SHA-256, so a rebuildable
        // cache avoids sync_all() barriers that stall teardown under load.
        temporary.persist(&self.path).map_err(|error| error.error)?;
        Ok(())
    }

    fn prune(&self, incoming: u64) -> io::Result<()> {
        let directory = self.path.parent().expect("cache has parent");
        let mut files = Vec::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if path == self.path
                || !entry.file_type()?.is_file()
                || !(name.ends_with(".cache") || name.starts_with(".tmp"))
            {
                continue;
            }
            let metadata = entry.metadata()?;
            files.push((metadata.modified()?, path, metadata.len()));
        }
        files.sort_by_key(|entry| entry.0);
        let mut total: u64 = files.iter().map(|entry| entry.2).sum();
        let mut count = files.len();
        for (_, path, length) in files {
            if total + incoming <= DIRECTORY_BYTES && count < DIRECTORY_FILES {
                break;
            }
            fs::remove_file(path)?;
            total -= length;
            count -= 1;
        }
        Ok(())
    }
}

/// Makes `command` keep its pipelines where this process does, unless the
/// command names a directory or an engine home of its own. A game that a tool
/// of an installed engine starts lies outside the install, so it could not find
/// the engine's caches itself.
pub fn share_directory(command: &mut Command) {
    let named = command
        .get_envs()
        .any(|(name, value)| value.is_some() && (name == DIRECTORY_ENV || name == crate::HOME_ENV));
    if named {
        return;
    }
    if let Some(directory) = directory() {
        command.env(DIRECTORY_ENV, directory);
    }
}

fn directory() -> Option<PathBuf> {
    std::env::var_os(DIRECTORY_ENV).map(PathBuf::from).or_else(|| {
        crate::AcaciaPaths::discover()
            .ok()
            .map(|paths| paths.cache_dir().join("pipelines"))
    })
}

fn running_executable_identity() -> Option<[u8; 24]> {
    executable_identity(&std::env::current_exe().ok()?).ok()
}

/// What tells one build of an executable from another: its length and the time
/// it was written. Reading the file instead would cost every start a pass over
/// the whole executable. Two builds that share both share a cache file, which
/// is safe: the driver looks a pipeline up by its content.
fn executable_identity(executable: &Path) -> io::Result<[u8; 24]> {
    let metadata = fs::metadata(executable)?;
    let written = metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let mut identity = [0; 24];
    identity[..8].copy_from_slice(&metadata.len().to_le_bytes());
    identity[8..].copy_from_slice(&written.as_nanos().to_le_bytes());
    Ok(identity)
}

#[cfg(test)]
#[path = "tests/pipeline_cache.rs"]
mod tests;

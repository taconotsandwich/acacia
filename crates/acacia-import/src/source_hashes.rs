//! The content hashes of a project's sources and of the import store's
//! objects, kept while the files' metadata says they did not change, in memory
//! and in a file between runs.
//!
//! The file is a cache: one that is missing, damaged, of another project or of
//! another version is ignored, and the files are hashed again.

use std::collections::BTreeMap;
use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use acacia_asset::{AssetKey, Sha256Digest, hash_bytes, hash_file, hash_reader};
use acacia_fs::file_stamp::{FileStamp, is_settled, read_if_changed};
use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "source-hashes";
const FILE_VERSION: u32 = 0;

#[derive(Default)]
pub(crate) struct SourceHashes {
    state: Mutex<State>,
    /// The time the tests say it is.
    #[cfg(test)]
    pub(crate) now: Mutex<Option<SystemTime>>,
    #[cfg(test)]
    pub(crate) hashed_bytes: std::sync::atomic::AtomicU64,
    #[cfg(test)]
    pub(crate) hashed_object_bytes: std::sync::atomic::AtomicU64,
}

#[derive(Default)]
struct State {
    /// Sources and objects, by project-relative path.
    sources: BTreeMap<String, SourceHash>,
    unsaved: bool,
    /// The stamp the file was last read under.
    file: Option<FileStamp>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SourceHashFile {
    version: u32,
    project: String,
    sources: BTreeMap<String, SourceHash>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SourceHash {
    stamp: SourceStamp,
    sha256: Sha256Digest,
}

/// The metadata that tells one content of a file from the next. Times count
/// from the Unix epoch.
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct SourceStamp {
    size: u64,
    modified: Duration,
    change: Option<Change>,
}

/// What the system alone writes: a program that restores a file's
/// modification time still moves its change time, and a file moved into the
/// place of another has its own inode.
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Change {
    time: Duration,
    inode: u64,
}

impl SourceStamp {
    /// `None` for a file written too close to `now` for its times to tell the
    /// next write from this one.
    fn of(metadata: &Metadata, now: SystemTime) -> Option<Self> {
        let modified = metadata.modified().ok()?;
        let change = change_of(metadata);
        let settled = is_settled(modified, now)
            && change
                .as_ref()
                .is_none_or(|change| is_settled(UNIX_EPOCH + change.time, now));
        settled.then_some(Self {
            size: metadata.len(),
            modified: modified.duration_since(UNIX_EPOCH).ok()?,
            change,
        })
    }
}

#[cfg(unix)]
fn change_of(metadata: &Metadata) -> Option<Change> {
    use std::os::unix::fs::MetadataExt;

    Some(Change {
        time: Duration::new(
            u64::try_from(metadata.ctime()).ok()?,
            u32::try_from(metadata.ctime_nsec()).ok()?,
        ),
        inode: metadata.ino(),
    })
}

/// The standard library offers neither a change time nor a file id here.
#[cfg(not(unix))]
fn change_of(_metadata: &Metadata) -> Option<Change> {
    None
}

impl SourceHashes {
    /// The hash of the source `key` at `path`, read from the file only when
    /// its metadata does not vouch for the hash already known.
    pub(crate) fn hash(&self, key: &AssetKey, path: &Path) -> io::Result<Sha256Digest> {
        self.hash_unless_known(key.path_without_scheme(), &path.metadata()?, || {
            #[cfg(test)]
            self.hashed_bytes
                .fetch_add(path.metadata()?.len(), std::sync::atomic::Ordering::Relaxed);
            hash_file(path)
        })
    }

    /// The hash of the import store's object open as `file` at `path`, by the
    /// same rule as a source. For checks of objects already in the store only:
    /// what is written, packed into a build or read is hashed whole.
    pub(crate) fn hash_object(&self, project_root: &Path, path: &Path, file: &File) -> io::Result<Sha256Digest> {
        let metadata = file.metadata()?;
        let read = || {
            #[cfg(test)]
            self.hashed_object_bytes
                .fetch_add(metadata.len(), std::sync::atomic::Ordering::Relaxed);
            hash_reader(file)
        };
        match path.strip_prefix(project_root).ok().and_then(Path::to_str) {
            Some(object) => self.hash_unless_known(object, &metadata, read),
            None => read(),
        }
    }

    /// `metadata` is taken before `read`, so a write that lands during it shows
    /// as a change the next time.
    fn hash_unless_known(
        &self,
        source: &str,
        metadata: &Metadata,
        read: impl FnOnce() -> io::Result<Sha256Digest>,
    ) -> io::Result<Sha256Digest> {
        let stamp = SourceStamp::of(metadata, self.now());
        if let Some(stamp) = &stamp
            && let Some(known) = self.state().sources.get(source)
            && known.stamp == *stamp
        {
            return Ok(known.sha256.clone());
        }
        let sha256 = read()?;
        if let Some(stamp) = stamp {
            let mut state = self.state();
            state.sources.insert(
                source.to_owned(),
                SourceHash {
                    stamp,
                    sha256: sha256.clone(),
                },
            );
            state.unsaved = true;
        }
        Ok(sha256)
    }

    /// Drop the hash of a source that is gone.
    pub(crate) fn forget(&self, key: &AssetKey) {
        let mut state = self.state();
        if state.sources.remove(key.path_without_scheme()).is_some() {
            state.unsaved = true;
        }
    }

    /// Take the hashes another run or service left in the project's file. The
    /// caller holds the project's import write lock until it has saved.
    pub(crate) fn load(&self, project_root: &Path) {
        let mut state = self.state();
        if let Some(sources) = read_if_changed(&file_path(project_root), &mut state.file, |file| {
            read_file(file, project_root)
        }) {
            state.sources = sources;
            state.unsaved = false;
        }
    }

    /// Write the hashes for the next run, if there are new ones, without those
    /// of files that are gone. A failure costs the next run the hashing.
    pub(crate) fn save(&self, project_root: &Path) {
        let mut state = self.state();
        if !state.unsaved {
            return;
        }
        state
            .sources
            .retain(|source, _| project_root.join(source).symlink_metadata().is_ok());
        let file = SourceHashFile {
            version: FILE_VERSION,
            project: acacia_paths::project_path_key(project_root),
            sources: std::mem::take(&mut state.sources),
        };
        let path = file_path(project_root);
        let written = serde_json::to_string(&file).map_err(io::Error::from).and_then(|body| {
            let checksum = hash_bytes(body.as_bytes());
            acacia_paths::durable_fs::atomic_write(&path, format!("{checksum}\n{body}").as_bytes())
        });
        state.sources = file.sources;
        match written {
            Ok(()) => state.unsaved = false,
            Err(error) => tracing::warn!(
                target: "acacia::import",
                %error,
                path = %path.display(),
                "could not keep the hashes of the project's sources for the next run"
            ),
        }
    }

    /// Take `path` as it is now for the file its known hash was taken from, as
    /// damage below the file system leaves it.
    #[cfg(all(test, feature = "import-worker-fixtures"))]
    pub(crate) fn vouch_for(&self, project_root: &Path, path: &Path) {
        let stamp = SourceStamp::of(&path.metadata().unwrap(), self.now()).unwrap();
        let name = path.strip_prefix(project_root).unwrap().to_str().unwrap();
        {
            let mut state = self.state();
            state.sources.get_mut(name).unwrap().stamp = stamp;
            state.unsaved = true;
        }
        // The next check reads the file again when it was just written.
        self.save(project_root);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg(not(test))]
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    #[cfg(test)]
    fn now(&self) -> SystemTime {
        self.now.lock().unwrap().unwrap_or_else(SystemTime::now)
    }
}

fn file_path(project_root: &Path) -> PathBuf {
    acacia_paths::project_cache_dir(project_root).join(FILE_NAME)
}

/// The hashes in `file`, or none unless every byte is as this project wrote it.
fn read_file(file: &Path, project_root: &Path) -> BTreeMap<String, SourceHash> {
    let sources = || {
        let text = std::fs::read_to_string(file).ok()?;
        let (checksum, body) = text.split_once('\n')?;
        if hash_bytes(body.as_bytes()).as_str() != checksum {
            return None;
        }
        let file: SourceHashFile = serde_json::from_str(body).ok()?;
        (file.version == FILE_VERSION && file.project == acacia_paths::project_path_key(project_root))
            .then_some(file.sources)
    };
    sources().unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/source_hashes/mod.rs"]
mod tests;

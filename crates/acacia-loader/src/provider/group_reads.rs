use alloc::sync::{Arc, Weak};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::AssetError;

/// Share only reads whose consumers overlap. Once the last extraction ends,
/// the bytes are released and the next fetch reads the current file again.
#[derive(Default)]
pub(super) struct GroupReads {
    active: Mutex<HashMap<GroupKey, Weak<GroupBytes>>>,
}

#[derive(Eq, Hash, PartialEq)]
struct GroupKey {
    path: PathBuf,
    size: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    changed: (i64, i64),
}

impl GroupKey {
    fn for_file(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Some(Self {
            path: path.to_path_buf(),
            size: metadata.len(),
            modified: metadata.modified().ok()?,
            #[cfg(unix)]
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }
}

#[derive(Default)]
struct GroupBytes {
    result: OnceLock<Result<Vec<u8>, AssetError>>,
}

impl GroupReads {
    pub(super) fn with_bytes<T>(
        &self,
        path: &Path,
        read: impl FnOnce() -> std::io::Result<Vec<u8>>,
        use_bytes: impl FnOnce(&[u8]) -> Result<T, AssetError>,
    ) -> Result<T, AssetError> {
        // Unsupported file timestamps must not introduce a stale cache entry.
        let Some(key) = GroupKey::for_file(path) else {
            return use_bytes(&read()?);
        };
        let group = {
            let mut active = self
                .active
                .lock()
                .expect("active group reads lock poisoned");
            active.retain(|_, group| group.strong_count() != 0);
            match active.get(&key).and_then(Weak::upgrade) {
                Some(group) => group,
                None => {
                    let group = Arc::new(GroupBytes::default());
                    active.insert(key, Arc::downgrade(&group));
                    group
                }
            }
        };
        let bytes = group
            .result
            .get_or_init(|| read().map_err(AssetError::from));
        use_bytes(bytes.as_ref().map_err(AssetError::clone_for_event)?)
    }
}

#[cfg(test)]
#[path = "../tests/provider/group_reads.rs"]
mod tests;

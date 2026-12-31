//! Telling whether a file changed since it was last read, from its metadata
//! alone.

use std::{
    path::Path,
    time::{Duration, SystemTime},
};

/// The coarsest modification-time resolution a supported file system keeps.
/// A write this soon after the stamp can leave the time unchanged.
const CLOCK_RESOLUTION: Duration = Duration::from_secs(2);

/// Whether a file last written at `written` can no longer change at `now`
/// without its time moving. A time in the future, as after the clock was set
/// back, says nothing about the next write.
pub fn is_settled(written: SystemTime, now: SystemTime) -> bool {
    now.duration_since(written).is_ok_and(|age| age >= CLOCK_RESOLUTION)
}

/// What a file's metadata said when it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    seen: Option<(u64, SystemTime)>,
    settled: bool,
}

impl FileStamp {
    /// Stamp `path` as it is now. A missing file stamps as absent, which
    /// stays settled until the file appears.
    pub fn of(path: &Path) -> Self {
        let Ok(metadata) = std::fs::metadata(path) else {
            return Self {
                seen: None,
                settled: true,
            };
        };
        let Ok(modified) = metadata.modified() else {
            return Self {
                seen: None,
                settled: false,
            };
        };
        Self {
            seen: Some((metadata.len(), modified)),
            settled: is_settled(modified, SystemTime::now()),
        }
    }

    /// Whether what was read under this stamp still holds for a file that
    /// stamps as `now`. A file modified too recently to rule out a second
    /// write within the same clock tick never vouches.
    pub fn vouches_for(&self, now: &Self) -> bool {
        self.settled && self.seen == now.seen
    }
}

/// Read `path` with `read` unless `stamp` vouches it has not changed since
/// the last read, recording the stamp it was read under.
///
/// The stamp is taken before the read, so a write that lands during the read
/// shows as a change on the next call.
pub fn read_if_changed<T>(path: &Path, stamp: &mut Option<FileStamp>, read: impl FnOnce(&Path) -> T) -> Option<T> {
    let now = FileStamp::of(path);
    if stamp.is_some_and(|stamp| stamp.vouches_for(&now)) {
        return None;
    }
    *stamp = Some(now);
    Some(read(path))
}

#[cfg(test)]
#[path = "tests/file_stamp.rs"]
mod tests;

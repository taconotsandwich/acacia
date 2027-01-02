//! A live group of assets loaded together by label or content group.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use acacia_core::AssetId;

use super::AssetSeam;
use crate::behavior::{BehaviorStep, Wait};

/// Why one asset of an [`AssetGroupHandle`] failed to load, the twin of the
/// managed `AssetLoadError`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetLoadError {
    /// The asset that failed.
    pub id: AssetId,
    /// What the loader reported.
    pub message: String,
}

/// The assets a label or content group names, loading together: the twin of
/// the managed `AssetGroupHandle`.
///
/// [`Assets::load_label`](super::Assets::load_label),
/// [`preload_label`](super::Assets::preload_label) and
/// [`load_group`](super::Assets::load_group) answer with one. It holds
/// every asset of the group resident until it drops, which disposes it, as the
/// managed `Dispose` does; like [`AssetHandle`](super::AssetHandle) it carries
/// its seam by value so the drop reaches the host's group table wherever it
/// runs. A handle the host no longer knows answers no progress, no assets and
/// no failure.
pub struct AssetGroupHandle {
    raw: u64,
    seam: AssetSeam,
}

impl AssetGroupHandle {
    pub(crate) fn adopt(raw: u64, seam: AssetSeam) -> Self {
        Self { raw, seam }
    }

    fn counts(&self) -> (usize, usize, usize) {
        counts(self.seam, self.raw)
    }

    /// The fraction of the group that has arrived, 0.0 to 1.0.
    pub fn progress(&self) -> f32 {
        self.seam.progress(self.raw).unwrap_or(0.0)
    }

    /// How many assets the group covers.
    pub fn total_count(&self) -> usize {
        self.counts().0
    }

    /// How many of the group's assets have loaded.
    pub fn loaded_count(&self) -> usize {
        self.counts().1
    }

    /// How many of the group's assets failed to load.
    pub fn failed_count(&self) -> usize {
        self.counts().2
    }

    /// Whether every asset of the group has loaded or failed.
    pub fn is_done(&self) -> bool {
        is_done(self.seam, self.raw)
    }

    /// Whether any asset of the group failed to load.
    pub fn has_failed(&self) -> bool {
        (self.seam.group_has_failed)(self.raw).unwrap_or(false)
    }

    /// Why the group's failed assets failed, in the order the loader reported.
    pub fn errors(&self) -> Vec<AssetLoadError> {
        let count = (self.seam.group_error_count)(self.raw).unwrap_or(0);
        let mut errors = Vec::with_capacity(count);
        for index in 0..count {
            let mut message = String::new();
            match (self.seam.group_error)(self.raw, index, &mut message) {
                Ok(id) => errors.push(AssetLoadError { id, message }),
                Err(_) => break,
            }
        }
        errors
    }

    /// Wait until the group is [done](Self::is_done), the twin of the managed
    /// `Ready` awaitable: resumes at once when already done, and otherwise
    /// polls once per `Update` frame. The wait does not hold the group, so a
    /// group dropped meanwhile ends it.
    pub fn ready(&self) -> BehaviorStep {
        let (seam, raw) = (self.seam, self.raw);
        Wait::until_condition(move || is_done(seam, raw))
    }
}

fn counts(seam: AssetSeam, raw: u64) -> (usize, usize, usize) {
    (seam.group_counts)(raw).unwrap_or((0, 0, 0))
}

fn is_done(seam: AssetSeam, raw: u64) -> bool {
    let (total, loaded, failed) = counts(seam, raw);
    loaded + failed >= total
}

impl Drop for AssetGroupHandle {
    fn drop(&mut self) {
        let _ = (self.seam.dispose_group)(self.raw);
    }
}

impl fmt::Debug for AssetGroupHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AssetGroupHandle")
            .field("raw", &self.raw)
            .finish()
    }
}

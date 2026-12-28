//! OS-level open-file requests delivered to the running application (for
//! example, macOS `kAEOpenDocuments` AppleEvents from Finder double-clicks).

use std::collections::VecDeque;
use std::path::PathBuf;

use acacia_ecs::Resource;

/// Queue of file paths the operating system asked this application to open.
///
/// Backends push paths as the OS delivers them (both at cold launch and while
/// the app is running) and wake the app for an update; application systems
/// drain them in arrival order.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PendingOpenFiles {
    paths: VecDeque<PathBuf>,
}

impl Resource for PendingOpenFiles {}

impl PendingOpenFiles {
    /// Enqueue one file path requested by the OS.
    pub fn push(&mut self, path: PathBuf) {
        self.paths.push_back(path);
    }

    /// Enqueue multiple file paths in order.
    pub fn extend<I: IntoIterator<Item = PathBuf>>(&mut self, iter: I) {
        self.paths.extend(iter);
    }

    /// Drain all queued file paths in FIFO order.
    pub fn drain(&mut self) -> Vec<PathBuf> {
        self.paths.drain(..).collect()
    }

    /// Whether any open-file requests are waiting.
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// Number of queued open-file requests.
    pub fn len(&self) -> usize {
        self.paths.len()
    }
}

#[cfg(test)]
#[path = "tests/open_files.rs"]
mod tests;

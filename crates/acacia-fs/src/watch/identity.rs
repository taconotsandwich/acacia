use std::{path::Path, sync::mpsc::Sender};

use notify_debouncer_full::{FileIdCache, RecommendedCache, WatchRoot, file_id::FileId};

use super::{Message, notify::RecursiveMode};

pub(super) struct ObservedCache {
    inner: RecommendedCache,
    sender: Sender<Message>,
}

impl ObservedCache {
    pub(super) fn new(sender: Sender<Message>) -> Self {
        Self {
            inner: RecommendedCache::default(),
            sender,
        }
    }
}

impl FileIdCache for ObservedCache {
    fn cached_file_id(&self, path: &Path) -> Option<impl AsRef<FileId>> {
        let id = self.inner.cached_file_id(path)?;
        // Reuse the identities upstream consults when resolving a rename.
        // This extends readiness across its paths without resolving renames
        // ourselves or changing the coalescer's event stream.
        let _ = self.sender.send(Message::Identity(path.to_owned(), *id.as_ref()));
        Some(id)
    }

    fn add_path(&mut self, path: &Path, mode: RecursiveMode) {
        self.inner.add_path(path, mode);
    }

    fn add_single_path(&mut self, path: &Path) {
        self.inner.add_single_path(path);
    }

    fn remove_path(&mut self, path: &Path) {
        self.inner.remove_path(path);
    }

    fn rescan(&mut self, roots: &[WatchRoot]) {
        self.inner.rescan(roots);
    }
}

use std::sync::{Arc, PoisonError, RwLock};

use super::snapshot::EditorPanelSnapshot;

/// The snapshot a [`SnapshotHandle`] currently holds, together with the version
/// it was published at.
#[derive(Clone, Debug)]
pub struct PublishedSnapshot {
    /// Publish counter. Starts at 1 for the snapshot the handle is built with
    /// and increases by one on every publish.
    pub version: u64,
    pub snapshot: Arc<EditorPanelSnapshot>,
}

/// A shared, versioned slot holding the editor's latest panel snapshot.
///
/// The session publishes through the handle every time it builds a snapshot.
/// Readers clone the handle (an `Arc` bump), take the current
/// `Arc<EditorPanelSnapshot>` with its version, and never deep-clone the
/// snapshot itself. The handle is `Send + Sync`, so a reader on another thread
/// sees the session's publishes.
///
/// Every publish raises the version, including a publish whose contents equal
/// the previous ones: a reader that kept the version it last saw can tell that
/// the session published again without comparing snapshots.
#[derive(Clone, Debug)]
pub struct SnapshotHandle {
    published: Arc<RwLock<PublishedSnapshot>>,
}

impl SnapshotHandle {
    /// Build a handle already holding `snapshot` at version 1.
    pub fn new(snapshot: EditorPanelSnapshot) -> Self {
        Self {
            published: Arc::new(RwLock::new(PublishedSnapshot {
                version: 1,
                snapshot: Arc::new(snapshot),
            })),
        }
    }

    /// Publish `snapshot` as the current value and return the shared `Arc` that
    /// readers will observe.
    pub fn publish(&self, snapshot: EditorPanelSnapshot) -> Arc<EditorPanelSnapshot> {
        let shared = Arc::new(snapshot);
        let mut published = self
            .published
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        published.version += 1;
        published.snapshot = Arc::clone(&shared);
        shared
    }

    /// The current snapshot with its version.
    pub fn read(&self) -> PublishedSnapshot {
        self.published
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The current version. Cheaper than [`Self::read`] for a reader that only
    /// needs to know whether the session published since it last looked.
    pub fn version(&self) -> u64 {
        self.published
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .version
    }
}

//! Import watcher steps for the tests of this crate and of the crates that
//! drive the editor with the package editors they link.

use acacia_editor::session::EditorSession;

use super::ImportWatcher;

/// Run the rescan a newly arrived folder asks for, then the imports it queues,
/// as ticks between two session calls would.
pub fn rescan(watcher: &mut ImportWatcher, session: &mut EditorSession) {
    watcher.reconciliation.request();
    watcher.tick(session, std::time::Instant::now());
    assert!(!watcher.reconciliation.is_pending(), "the rescan ran");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while watcher.in_flight.is_some()
        || watcher.dependency_index_retry_in_flight
        || watcher.pending_imports.has_pending()
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the rescan's imports never finished"
        );
        std::thread::yield_now();
        watcher.tick(session, std::time::Instant::now());
    }
}

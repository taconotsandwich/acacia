//! Answering read-only editor routes from a published snapshot.
//!
//! Every route in the registry declares a [`RouteKind`]. A `Query` route reads
//! authored state and writes nothing, so it does not need the editor session at
//! all: it can be answered from the [`SnapshotHandle`] the session publishes
//! through. [`SnapshotQueryRouter`] is that reader. It owns a handle and a
//! stateless [`EditorHost`], and it has no way to reach an [`EditorSession`] --
//! not a borrow, not a field, not a parameter. A query answered here therefore
//! cannot observe or disturb live session state, and a caller holding only a
//! handle can serve queries while the session is busy elsewhere.
//!
//! [`SnapshotQueryRouter::dispatch`] returns `None` only for what it will not
//! serve at all: mutating routes and unknown APIs. Every `Query` route in the
//! registry is answered from the handle, so a query never reaches the session.
//!
//! [`EditorSession`]: acacia_editor::session::EditorSession

use acacia_editor::host::EditorHost;
use acacia_editor::state::SnapshotHandle;
use acacia_editor_protocol::routes::{RouteKind, route_spec};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

/// Serves `Query` routes from the editor's published snapshot.
///
/// Clone-cheap: the handle is an `Arc` and the host is a unit value.
#[derive(Clone, Debug)]
pub struct SnapshotQueryRouter {
    host: EditorHost,
    snapshots: SnapshotHandle,
}

impl SnapshotQueryRouter {
    /// Read queries from the snapshot `snapshots` publishes.
    pub fn new(snapshots: SnapshotHandle) -> Self {
        Self {
            host: EditorHost,
            snapshots,
        }
    }

    /// The handle this router reads, for a caller that wants to publish through
    /// it or watch its version.
    pub fn snapshots(&self) -> &SnapshotHandle {
        &self.snapshots
    }

    /// The publish version the next answer will be served from.
    pub fn version(&self) -> u64 {
        self.snapshots.version()
    }

    /// Answer `request` from the published snapshot.
    ///
    /// `None` means the caller has to run `request` against the editor session,
    /// and only two things produce it: an unknown API, or a route that is not a
    /// query. Every registered `Query` route is answered here. Argument-shape
    /// errors are answered here too, exactly as the session dispatch answers
    /// them, so a malformed query never reaches the session either.
    pub fn dispatch(&self, request: &EditorHostRequest) -> Option<EditorHostResponse> {
        let spec = route_spec(&request.api)?;
        if spec.kind != RouteKind::Query {
            return None;
        }
        let route = match self.host.validate_request_spec(spec, request) {
            Ok(route) => route,
            Err(response) => return Some(response),
        };
        let published = self.snapshots.read();
        Some(self.host.answer_query(&published.snapshot, route, request))
    }
}

#[cfg(test)]
#[path = "tests/snapshot_queries/mod.rs"]
mod tests;

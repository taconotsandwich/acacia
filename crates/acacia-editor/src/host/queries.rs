//! Query routes answered from a published [`EditorPanelSnapshot`] alone.
//!
//! Every function reachable from [`EditorHost::answer_query`] takes the snapshot
//! by reference and never sees an [`crate::session::EditorSession`]. That is the
//! whole point: a host holding a `SnapshotHandle` can serve these routes without
//! owning, or even being able to reach, the authoring session. The session
//! dispatch path calls the same functions with its own freshly built snapshot,
//! so the two surfaces cannot drift.

#[path = "queries/assets.rs"]
pub(in crate::host) mod assets;
#[path = "queries/graph.rs"]
pub(in crate::host) mod graph;
#[path = "queries/packages.rs"]
pub(in crate::host) mod packages;
#[path = "queries/session.rs"]
pub(in crate::host) mod session;
#[path = "queries/world.rs"]
pub(in crate::host) mod world;

use acacia_editor_protocol::routes::{ApplicationRoute, HostRoute, JobsRoute};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

use crate::state::EditorPanelSnapshot;

use super::EditorHost;

impl EditorHost {
    /// Answer `route` from `snapshot` with no access to an editor session.
    ///
    /// `None` means the route is one this host cannot serve from a snapshot yet
    /// and the caller must fall back to the session dispatch path. The absence
    /// of a session parameter is the contract the dispatch tests pin: nothing
    /// reachable from here can read or mutate live session state.
    pub fn answer_query(
        &self,
        snapshot: &EditorPanelSnapshot,
        route: HostRoute,
        request: &EditorHostRequest,
    ) -> Option<EditorHostResponse> {
        if snapshot.package_refresh_recovery_pending && !allowed_during_package_recovery(&route) {
            return Some(package_recovery_response(
                &snapshot.package_refresh_recovery_message,
            ));
        }
        match route {
            HostRoute::Headless(route) => session::answer_headless(snapshot, route, request),
            HostRoute::Application(route) => session::answer_application(snapshot, route),
            HostRoute::Build(route) => session::answer_build(snapshot, route),
            HostRoute::Diagnostics(route) => session::answer_diagnostics(snapshot, route, request),
            HostRoute::Jobs(route) => session::answer_jobs(snapshot, route),
            HostRoute::Launcher(route) => session::answer_launcher(snapshot, route, request),
            HostRoute::Undo(route) => session::answer_undo(snapshot, route),
            HostRoute::Assets(route) => assets::answer(snapshot, route, request),
            HostRoute::Graph(route) => graph::answer(snapshot, route),
            HostRoute::Inspection(route) => {
                super::routes::inspection::answer_queries(snapshot, route, request)
            }
            HostRoute::Packages(route) => packages::answer(snapshot, route),
            HostRoute::World(route) => world::answer(snapshot, route, request),
            HostRoute::WorldDocument(route) => world::answer_document(snapshot, route, request),
            // Authoring bakes run a live backend rather than reading authored
            // state; they stay on the session path.
            HostRoute::Authoring(_) => None,
        }
    }
}

/// The routes that stay answerable while an interrupted package refresh still
/// needs recovery. Shared by the snapshot path and the session path so both
/// refuse exactly the same set.
pub(in crate::host) fn allowed_during_package_recovery(route: &HostRoute) -> bool {
    matches!(
        route,
        HostRoute::Packages(_)
            | HostRoute::Diagnostics(_)
            | HostRoute::Inspection(_)
            | HostRoute::Jobs(JobsRoute::SessionJobsList)
            | HostRoute::Application(
                ApplicationRoute::EditorApplicationSession
                    | ApplicationRoute::EditorApplicationPlayModeState
                    | ApplicationRoute::EditorApplicationPlayStateSnapshot
            )
    )
}

pub(in crate::host) fn package_recovery_response(message: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        format!(
            "Project operation is unavailable until package refresh recovery succeeds: {message}"
        ),
    )
}

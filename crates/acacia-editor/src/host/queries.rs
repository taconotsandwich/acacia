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
#[path = "queries/session.rs"]
pub(in crate::host) mod session;
#[path = "queries/world.rs"]
pub(in crate::host) mod world;

use acacia_editor_protocol::routes::{ApplicationRoute, JobsRoute, Route};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

use crate::state::EditorPanelSnapshot;

use super::EditorHost;

impl EditorHost {
    /// Answer `route` from `snapshot` with no access to an editor session.
    ///
    /// Every `Query` route in the registry is answered here, so the dispatch
    /// path has no session fallback left to take: the return type is a response,
    /// not an option. A route that is not a query has no arm at all and is
    /// reported as missing, which is what makes the snapshot path structurally
    /// unable to reach a mutating handler. The absence of a session parameter is
    /// the other half of that contract: nothing reachable from here can read or
    /// mutate live session state.
    pub fn answer_query(
        &self,
        snapshot: &EditorPanelSnapshot,
        route: Route,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        if snapshot.package_refresh_recovery_pending && !allowed_during_package_recovery(&route) {
            return package_recovery_response(&snapshot.package_refresh_recovery_message);
        }
        let answered = match route {
            Route::Headless(route) => session::answer_headless(snapshot, route),
            Route::Application(route) => session::answer_application(snapshot, route),
            Route::Build(route) => session::answer_build(snapshot, route),
            Route::Diagnostics(route) => session::answer_diagnostics(snapshot, route, request),
            Route::Jobs(route) => session::answer_jobs(snapshot, route),
            Route::Launcher(route) => session::answer_launcher(snapshot, route, request),
            Route::Undo(route) => session::answer_undo(snapshot, route),
            Route::Assets(route) => assets::answer(snapshot, route, request),
            Route::Authoring(_)
            | Route::Packages(_)
            | Route::Live(_)
            | Route::ManagedEditor(_)
            | Route::Project(_)
            | Route::Agentic(_) => None,
            Route::Package(route) => super::package_routes::query(snapshot, route, request),
            Route::Inspection(route) => super::routes::inspection::answer_queries(snapshot, route, request),
            Route::World(route) => world::answer(snapshot, route, request),
            Route::WorldDocument(route) => world::answer_document(snapshot, route, request),
        };
        answered.unwrap_or_else(|| Self::missing_route(&request.api))
    }
}

/// The routes that stay answerable while an interrupted package refresh still
/// needs recovery. Shared by the snapshot path and the session path so both
/// refuse exactly the same set.
pub(in crate::host) fn allowed_during_package_recovery(route: &Route) -> bool {
    matches!(
        route,
        Route::Packages(_)
            | Route::Diagnostics(_)
            | Route::Inspection(_)
            | Route::Jobs(JobsRoute::SessionJobsList)
            | Route::Application(
                ApplicationRoute::EditorApplicationSession
                    | ApplicationRoute::EditorApplicationPlayModeState
                    | ApplicationRoute::EditorApplicationPlayStateSnapshot
            )
    )
}

pub(in crate::host) fn package_recovery_response(message: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        format!("Project operation is unavailable until package refresh recovery succeeds: {message}"),
    )
}

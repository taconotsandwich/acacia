use acacia_editor_protocol::routes::{ApplicationRoute, HostRoute, JobsRoute};

use crate::session::EditorSession;

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

pub(super) mod application;
pub(super) mod assets;
pub(super) mod authoring;
pub(super) mod build;
pub(super) mod diagnostics;
#[cfg(feature = "editor-package-acacia-graph")]
pub(super) mod graph;
pub(super) mod headless;
pub(super) mod inspection;
pub(super) mod jobs;
pub(super) mod launcher;
pub(super) mod packages;
pub(super) mod undo;
pub(super) mod world;
pub(super) mod world_document;

pub(super) fn dispatch(
    session: &mut EditorSession,
    route: HostRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    if session.package_refresh_recovery_pending() && !allowed_during_package_recovery(&route) {
        return EditorHostResponse::error(
            acacia_editor_protocol::EditorHostErrorKind::State,
            format!(
                "Project operation is unavailable until package refresh recovery succeeds: {}",
                session.package_refresh_recovery_message()
            ),
        );
    }
    match route {
        HostRoute::Headless(route) => headless::dispatch(session, route, request),
        HostRoute::Application(route) => application::dispatch(session, route, request),
        HostRoute::Authoring(route) => authoring::dispatch(session, route, request),
        HostRoute::Build(route) => build::dispatch(session, route, request),
        HostRoute::Packages(route) => packages::dispatch(session, route, request),
        HostRoute::WorldDocument(route) => world_document::dispatch(session, route, request),
        HostRoute::Launcher(route) => launcher::dispatch(session, route, request),
        HostRoute::Assets(route) => assets::dispatch(session, route, request),
        HostRoute::Undo(route) => undo::dispatch(session, route, request),
        HostRoute::World(route) => world::dispatch(session, route, request),
        HostRoute::Inspection(route) => inspection::dispatch(session, route, request),
        HostRoute::Diagnostics(route) => diagnostics::dispatch(session, route, request),
        #[cfg(feature = "editor-package-acacia-graph")]
        HostRoute::Graph(route) => graph::dispatch(session, route, request),
        #[cfg(not(feature = "editor-package-acacia-graph"))]
        HostRoute::Graph(_) => EditorHostResponse::error(
            acacia_editor_protocol::EditorHostErrorKind::MissingRoute,
            "This editor build does not include engine package 'acacia-graph'.",
        ),
        HostRoute::Jobs(route) => jobs::dispatch(session, route, request),
    }
}

fn allowed_during_package_recovery(route: &HostRoute) -> bool {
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

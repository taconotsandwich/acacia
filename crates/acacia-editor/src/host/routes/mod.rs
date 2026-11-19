use acacia_editor_protocol::routes::HostRoute;

use crate::host::queries::{allowed_during_package_recovery, package_recovery_response};
use crate::session::EditorSession;

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-graph"
))]
mod animation;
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
        return package_recovery_response(&session.package_refresh_recovery_message());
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
        #[cfg(all(
            feature = "editor-package-acacia-animation3d",
            feature = "editor-package-acacia-graph"
        ))]
        HostRoute::Animation(route) => animation::dispatch(session, route, request),
        #[cfg(not(all(
            feature = "editor-package-acacia-animation3d",
            feature = "editor-package-acacia-graph"
        )))]
        HostRoute::Animation(_) => EditorHostResponse::error(
            acacia_editor_protocol::EditorHostErrorKind::MissingRoute,
            "This editor build does not include engine packages 'acacia-animation3d' and 'acacia-graph'.",
        ),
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

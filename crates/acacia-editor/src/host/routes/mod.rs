use acacia_editor_protocol::routes::Route;

use crate::host::EditorHost;
use crate::host::queries::{allowed_during_package_recovery, package_recovery_response};
use crate::session::EditorSession;

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

pub(super) mod application;
pub(super) mod assets;
pub(super) mod authoring;
pub(super) mod build;
pub(super) mod diagnostics;
pub(super) mod headless;
pub(super) mod inspection;
pub(super) mod jobs;
pub(super) mod launcher;
pub(super) mod packages;
pub mod profiler;
pub(super) mod undo;
pub(super) mod world;
pub(super) mod world_document;

pub(super) fn dispatch(session: &mut EditorSession, route: Route, request: &EditorHostRequest) -> EditorHostResponse {
    if session.package_refresh_recovery_pending() && !allowed_during_package_recovery(&route) {
        return package_recovery_response(&session.package_refresh_recovery_message());
    }
    match route {
        Route::Headless(route) => headless::dispatch(session, route),
        Route::Application(route) => application::dispatch(session, route, request),
        Route::Authoring(route) => authoring::dispatch(session, route, request),
        Route::Build(route) => build::dispatch(session, route, request),
        Route::Packages(route) => packages::dispatch(session, route, request),
        Route::WorldDocument(route) => world_document::dispatch(session, route, request),
        Route::Launcher(route) => launcher::dispatch(session, route, request),
        Route::Assets(route) => assets::dispatch(session, route, request),
        Route::Undo(route) => undo::dispatch(session, route, request),
        Route::World(route) => world::dispatch(session, route, request),
        Route::Inspection(route) => inspection::dispatch(session, route, request),
        Route::Diagnostics(route) => diagnostics::dispatch(session, route, request),
        Route::Package(route) => super::package_routes::dispatch(session, route, request),
        Route::Jobs(route) => jobs::dispatch(session, route, request),
        Route::Live(_) | Route::ManagedEditor(_) | Route::Project(_) | Route::Agentic(_) => {
            EditorHost::missing_route(&request.api)
        }
    }
}

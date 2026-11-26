//! Answers `Authoring.Navigation.Bake`: a bare session bakes before it
//! answers, and a running editor bakes as a job in a play child of its own.

use acacia_editor::host::package_routes::{
    LiveRouteServices, PACKAGE_LIVE_ROUTE_HANDLERS, PACKAGE_ROUTE_HANDLERS,
    PackageLiveRouteHandler, PackageRouteHandler, no_query,
};
use acacia_editor::host::{
    command_response, nav_bake_message, nav_bake_report_value, nav_bake_request,
};
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
    routes::{PackageRoute, job_finished_value, job_start_value},
};

use crate::routes::NavigationRoute;

#[linkme::distributed_slice(PACKAGE_ROUTE_HANDLERS)]
static HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-navigation-core",
    dispatch,
    query: no_query,
};

#[linkme::distributed_slice(PACKAGE_LIVE_ROUTE_HANDLERS)]
static LIVE_HANDLER: PackageLiveRouteHandler = PackageLiveRouteHandler {
    package: "acacia-navigation-core",
    dispatch: dispatch_live,
};

fn unknown(route: PackageRoute) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("Unknown navigation operation '{}'.", route.operation),
    )
}

/// A bare session has no background work, so it bakes against its play
/// backend before it answers and the job is already over.
fn dispatch(
    session: &mut EditorSession,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let Some(NavigationRoute::Bake) = NavigationRoute::from_operation(route.operation) else {
        return unknown(route);
    };
    let bake = match nav_bake_request(request) {
        Ok(bake) => bake,
        Err(response) => return response,
    };
    match session.bake_navmesh(&bake.vertices, &bake.indices, &bake.params) {
        Ok(report) => EditorHostResponse::success(Some(job_finished_value(
            nav_bake_message(&report),
            nav_bake_report_value(&report),
        ))),
        Err(message) => EditorHostResponse::error(EditorHostErrorKind::State, message),
    }
}

/// A running editor bakes in a play child of its own, so a large bake holds up
/// nothing else, and answers at once with the job's id.
fn dispatch_live(
    services: &dyn LiveRouteServices,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let NavigationRoute::Bake = NavigationRoute::from_operation(route.operation)?;
    let bake = match nav_bake_request(request) {
        Ok(bake) => bake,
        Err(response) => return Some(response),
    };
    let Some(job) = services.start_navmesh_bake(bake) else {
        return Some(EditorHostResponse::error(
            EditorHostErrorKind::State,
            "Background work is shut down.",
        ));
    };
    let message = "Baking a navmesh.".to_string();
    let value = job_start_value(Some(job.as_u64()), message.clone());
    Some(command_response(
        EditorCommandResult::succeeded(message, "navigation", vec![EditorRefreshHint::Jobs]),
        Some(value),
    ))
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

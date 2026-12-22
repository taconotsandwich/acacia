//! Answers `Session.Navigation.Bake`: a bare session bakes before it
//! answers, and a running editor bakes as a job in a play child of its own
//! that an agentic run follows to its end.

use acacia_editor::host::package_routes::{LiveRouteServices, PackageLiveRouteHandler, PackageRouteHandler, no_query};
use acacia_editor::host::{command_response, nav_bake_message, nav_bake_report_value, nav_bake_request};
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::PackageRoute,
};
use std::collections::BTreeMap;

use crate::routes::NavigationRoute;

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-navigation-core",
    dispatch,
    query: no_query,
};

const LIVE_HANDLER: PackageLiveRouteHandler = PackageLiveRouteHandler {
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
/// backend before it answers with the report.
fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(NavigationRoute::Bake) = NavigationRoute::from_operation(route.operation) else {
        return unknown(route);
    };
    let bake = match nav_bake_request(request) {
        Ok(bake) => bake,
        Err(response) => return response,
    };
    match session.bake_nav_mesh(&bake.vertices, &bake.indices, &bake.params) {
        Ok(report) => EditorHostResponse::success(Some(EditorHostValue::Object(BTreeMap::from([
            ("message".to_owned(), nav_bake_message(&report).into()),
            ("result".to_owned(), nav_bake_report_value(&report)),
        ])))),
        Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
    }
}

/// A running editor bakes in a play child of its own, so a large bake holds up
/// nothing else, and answers at once.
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
    if services.start_nav_mesh_bake(bake).is_none() {
        return Some(EditorHostResponse::error(
            EditorHostErrorKind::State,
            "Background work is shut down.",
        ));
    }
    let message = "Baking a navmesh.".to_string();
    let value = EditorHostValue::Object(BTreeMap::from([("message".to_owned(), message.clone().into())]));
    Some(command_response(
        EditorCommandResult::succeeded(message, "navigation", vec![EditorRefreshHint::Jobs]),
        Some(value),
    ))
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
    registry.add(LIVE_HANDLER);
}

//! Answers the terrain2d routes. The `Terrain2D` and `Spline2D` queries are
//! pure geometry that any session answers from the request alone; the shape
//! tool lives in the managed editor, so only a running editor answers its
//! routes.

use acacia_editor::host::package_routes::{LiveRouteServices, PackageLiveRouteHandler, PackageRouteHandler};
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::PackageRoute};

use crate::routes::Terrain2DRoute;
use crate::{spline, terrain};

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-terrain2d",
    dispatch,
    query,
};

const LIVE_HANDLER: PackageLiveRouteHandler = PackageLiveRouteHandler {
    package: "acacia-terrain2d",
    dispatch: dispatch_live,
};

/// The wire kind of the event the shape tool's selection change raises.
const POINT_SELECTION_CHANGED: &str = "terrain2dPointSelectionChanged";

fn is_shape_tool(route: Terrain2DRoute) -> bool {
    matches!(
        route,
        Terrain2DRoute::ShapeToolGetState
            | Terrain2DRoute::ShapeToolSetSelectedPoint
            | Terrain2DRoute::ShapeToolSelectionChanged
    )
}

fn unknown(route: PackageRoute) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("Unknown terrain2d operation '{}'.", route.operation),
    )
}

fn query(
    _snapshot: &EditorPanelSnapshot,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let route = Terrain2DRoute::from_operation(route.operation)?;
    (!is_shape_tool(route)).then(|| answer(route, request))
}

/// Answers a geometry query.
fn answer(route: Terrain2DRoute, request: &EditorHostRequest) -> EditorHostResponse {
    if spline::is_spline(route) {
        spline::answer(route, request)
    } else {
        terrain::answer(route, request)
    }
}

fn dispatch(_session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(operation) = Terrain2DRoute::from_operation(route.operation) else {
        return unknown(route);
    };
    if is_shape_tool(operation) {
        return EditorHostResponse::error(
            EditorHostErrorKind::State,
            "The Terrain2D shape tool requires a live editor session",
        );
    }
    answer(operation, request)
}

fn dispatch_shape_tool(
    services: &dyn LiveRouteServices,
    request: &EditorHostRequest,
    request_frame: bool,
) -> EditorHostResponse {
    let response = services.dispatch_managed_route(request);
    if response.is_success() {
        if request_frame {
            services.request_viewport_frame();
        }
        return response;
    }
    if response
        .error
        .as_ref()
        .is_some_and(|error| error.kind == EditorHostErrorKind::MissingRoute)
    {
        return EditorHostResponse::error(
            EditorHostErrorKind::State,
            "The Terrain2D shape tool handler is not loaded.",
        );
    }
    response
}

/// The shape tool's routes reach the managed tool; the geometry queries go to
/// the session handler, as in a bare session.
fn dispatch_live(
    services: &dyn LiveRouteServices,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let operation = Terrain2DRoute::from_operation(route.operation)?;
    match operation {
        Terrain2DRoute::ShapeToolSelectionChanged => Some(services.notify_tool_event(POINT_SELECTION_CHANGED, false)),
        Terrain2DRoute::ShapeToolGetState | Terrain2DRoute::ShapeToolSetSelectedPoint => Some(dispatch_shape_tool(
            services,
            request,
            operation == Terrain2DRoute::ShapeToolSetSelectedPoint,
        )),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
    registry.add(LIVE_HANDLER);
}

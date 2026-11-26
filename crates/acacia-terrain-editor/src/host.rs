//! Answers the terrain2d routes. The shape outline queries are pure geometry
//! that any session answers from the request alone; the shape tool lives in
//! the managed editor, so only a running editor answers its routes.

use acacia_editor::host::package_routes::{
    LiveRouteServices, PACKAGE_LIVE_ROUTE_HANDLERS, PACKAGE_ROUTE_HANDLERS,
    PackageLiveRouteHandler, PackageRouteHandler,
};
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::PackageRoute,
};

use crate::outline;
use crate::routes::Terrain2DRoute;

#[linkme::distributed_slice(PACKAGE_ROUTE_HANDLERS)]
static HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-terrain2d",
    dispatch,
    query,
};

#[linkme::distributed_slice(PACKAGE_LIVE_ROUTE_HANDLERS)]
static LIVE_HANDLER: PackageLiveRouteHandler = PackageLiveRouteHandler {
    package: "acacia-terrain2d",
    dispatch: dispatch_live,
};

/// The managed editor's query callback for the engine-shipped shape tool.
const SHAPE_TOOL: &str = "InvokeTerrain2DShapeTool";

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
    (!is_shape_tool(route)).then(|| outline::answer(route, request))
}

fn dispatch(
    _session: &mut EditorSession,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let Some(operation) = Terrain2DRoute::from_operation(route.operation) else {
        return unknown(route);
    };
    if is_shape_tool(operation) {
        return EditorHostResponse::error(
            EditorHostErrorKind::State,
            "The Terrain2D shape tool requires a live editor session",
        );
    }
    outline::answer(operation, request)
}

/// The shape tool's routes reach the managed tool; the outline queries go to
/// the session handler, as in a bare session.
fn dispatch_live(
    services: &dyn LiveRouteServices,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let operation = Terrain2DRoute::from_operation(route.operation)?;
    match operation {
        Terrain2DRoute::ShapeToolSelectionChanged => {
            services.raise_event(POINT_SELECTION_CHANGED);
            Some(EditorHostResponse::success(None))
        }
        Terrain2DRoute::ShapeToolGetState | Terrain2DRoute::ShapeToolSetSelectedPoint => {
            Some(match services.managed_tool_query(SHAPE_TOOL, request) {
                Ok(value) => {
                    if operation == Terrain2DRoute::ShapeToolSetSelectedPoint {
                        services.request_viewport_frame();
                    }
                    EditorHostResponse::success(Some(value))
                }
                Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error),
            })
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

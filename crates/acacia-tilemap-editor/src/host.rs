//! Answers the tilemap3d routes. The tile data query is a pure function of its
//! request and resolving a tile data path reads the session's project, so any
//! session answers them; the brush lives in the managed editor, so only a
//! running editor answers its routes.

use acacia_editor::host::package_routes::{
    LiveRouteServices, PACKAGE_LIVE_ROUTE_HANDLERS, PACKAGE_ROUTE_HANDLERS,
    PackageLiveRouteHandler, PackageRouteHandler,
};
use acacia_editor::host::route_args::string_arg;
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::PackageRoute,
};

use crate::routes::Tilemap3DRoute;
use crate::tile_data;

#[linkme::distributed_slice(PACKAGE_ROUTE_HANDLERS)]
static HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-tilemap3d",
    dispatch,
    query,
};

#[linkme::distributed_slice(PACKAGE_LIVE_ROUTE_HANDLERS)]
static LIVE_HANDLER: PackageLiveRouteHandler = PackageLiveRouteHandler {
    package: "acacia-tilemap3d",
    dispatch: dispatch_live,
};

/// The managed editor's query callback for the engine-shipped brush.
const BRUSH: &str = "InvokeTilemap3DBrush";

/// The wire kind of the event a brush change raises.
const BRUSH_CHANGED: &str = "tilemap3dBrushChanged";

fn unknown(route: PackageRoute) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("Unknown tilemap3d operation '{}'.", route.operation),
    )
}

fn query(
    _snapshot: &EditorPanelSnapshot,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match Tilemap3DRoute::from_operation(route.operation)? {
        Tilemap3DRoute::TileDataQuery => Some(tile_data::answer(request)),
        // Resolving a path reads the project and the brush needs the live
        // editor: neither arrives here.
        Tilemap3DRoute::ResolveTileDataPath
        | Tilemap3DRoute::BrushGetState
        | Tilemap3DRoute::BrushSetState
        | Tilemap3DRoute::BrushChanged => None,
    }
}

fn dispatch(
    session: &mut EditorSession,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let Some(operation) = Tilemap3DRoute::from_operation(route.operation) else {
        return unknown(route);
    };
    match operation {
        Tilemap3DRoute::TileDataQuery => tile_data::answer(request),
        Tilemap3DRoute::ResolveTileDataPath => {
            let stem = match string_arg(request, "stem") {
                Ok(stem) => stem,
                Err(response) => return response,
            };
            match session.resolve_tilemap3d_data_path(&stem) {
                Ok(path) => EditorHostResponse::success(Some(path.into())),
                Err(error) => {
                    EditorHostResponse::error(EditorHostErrorKind::State, error.to_string())
                }
            }
        }
        Tilemap3DRoute::BrushGetState
        | Tilemap3DRoute::BrushSetState
        | Tilemap3DRoute::BrushChanged => EditorHostResponse::error(
            EditorHostErrorKind::State,
            "The Tilemap3D brush requires a live editor session",
        ),
    }
}

/// The brush routes reach the managed brush; the tile data routes go to the
/// session handler, as in a bare session.
fn dispatch_live(
    services: &dyn LiveRouteServices,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let operation = Tilemap3DRoute::from_operation(route.operation)?;
    match operation {
        Tilemap3DRoute::BrushChanged => {
            services.raise_event(BRUSH_CHANGED);
            services.request_viewport_frame();
            Some(EditorHostResponse::success(None))
        }
        Tilemap3DRoute::BrushGetState | Tilemap3DRoute::BrushSetState => {
            Some(match services.managed_tool_query(BRUSH, request) {
                Ok(value) => {
                    if operation == Tilemap3DRoute::BrushSetState {
                        services.request_viewport_frame();
                    }
                    EditorHostResponse::success(Some(value))
                }
                Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error),
            })
        }
        Tilemap3DRoute::TileDataQuery | Tilemap3DRoute::ResolveTileDataPath => None,
    }
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

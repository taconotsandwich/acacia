//! Answers the tilemap3d routes. The tile data query is a pure function of its
//! request, and resolving a tile data path and reading a tileset's tiles read
//! the session's project, so any session answers them. Building a tileset from
//! a model loads it into the World View's app, so only a session linking the
//! World View answers it. The brush lives in the managed editor, so only a
//! running editor answers its routes.

use acacia_editor::host::package_routes::{LiveRouteServices, PackageLiveRouteHandler, PackageRouteHandler};
use acacia_editor::host::route_args::string_arg;
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::PackageRoute};

use crate::routes::Tilemap3DRoute;
use crate::{tile_data, tileset_tiles};

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-tilemap3d",
    dispatch,
    query,
};

const LIVE_HANDLER: PackageLiveRouteHandler = PackageLiveRouteHandler {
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
    snapshot: &EditorPanelSnapshot,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match Tilemap3DRoute::from_operation(route.operation)? {
        Tilemap3DRoute::TileDataQuery => Some(tile_data::answer(request)),
        Tilemap3DRoute::AssetsTileset3DGetTiles => Some(tileset_tiles::answer(&snapshot.project_path, request, |_| {})),
        // Resolving a path and building a tileset need the session, and the
        // brush needs the live editor.
        Tilemap3DRoute::ResolveTileDataPath
        | Tilemap3DRoute::Tileset3DFromSelectedModel
        | Tilemap3DRoute::BrushGetState
        | Tilemap3DRoute::BrushSetState
        | Tilemap3DRoute::BrushChanged => None,
    }
}

fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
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
            match session.resolve_tilemap_3d_data_path(&stem) {
                Ok(path) => EditorHostResponse::success(Some(path.into())),
                Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
            }
        }
        Tilemap3DRoute::Tileset3DFromSelectedModel => from_selected_model(session, request),
        Tilemap3DRoute::AssetsTileset3DGetTiles => tileset_tiles::answer(session.project_path(), request, |failed| {
            session.editor_state().report_failed_load(failed);
        }),
        Tilemap3DRoute::BrushGetState | Tilemap3DRoute::BrushSetState | Tilemap3DRoute::BrushChanged => {
            EditorHostResponse::error(
                EditorHostErrorKind::State,
                "The Tilemap3D brush requires a live editor session",
            )
        }
    }
}

#[cfg(feature = "world-view")]
fn from_selected_model(session: &EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let collision = match string_arg(request, "collision") {
        Ok(collision) => collision,
        Err(response) => return response,
    };
    match crate::tileset_from_model::from_selected_model(session, &collision) {
        Ok(value) => EditorHostResponse::success(Some(value)),
        Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error),
    }
}

#[cfg(not(feature = "world-view"))]
fn from_selected_model(_session: &EditorSession, _request: &EditorHostRequest) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        "Tileset3D model conversion requires a live editor session",
    )
}

/// The brush routes reach the managed brush; the others go to the session
/// handler, as in a bare session.
fn dispatch_live(
    services: &dyn LiveRouteServices,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let operation = Tilemap3DRoute::from_operation(route.operation)?;
    match operation {
        Tilemap3DRoute::BrushChanged => Some(services.notify_tool_event(BRUSH_CHANGED, true)),
        Tilemap3DRoute::BrushGetState | Tilemap3DRoute::BrushSetState => {
            Some(services.query_managed_tool(BRUSH, request, operation == Tilemap3DRoute::BrushSetState))
        }
        Tilemap3DRoute::TileDataQuery
        | Tilemap3DRoute::ResolveTileDataPath
        | Tilemap3DRoute::Tileset3DFromSelectedModel
        | Tilemap3DRoute::AssetsTileset3DGetTiles => None,
    }
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
    registry.add(LIVE_HANDLER);
}

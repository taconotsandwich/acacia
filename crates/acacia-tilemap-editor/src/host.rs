//! Answers the shared tilemap routes by delegating dimension-specific queries
//! and path resolution to registered [`TilemapDimensionHandler`] entries and
//! forwarding brush routes to the live managed editor.

use acacia_asset::FailedLoad;
use acacia_editor::host::package_routes::{LiveRouteServices, PackageLiveRouteHandler, PackageRouteHandler};
use acacia_editor::host::route_args::string_arg;
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::PackageRoute};

use crate::dimension::TilemapDimension;
use crate::routes::TilemapRoute;

/// Dimension-specific handler registered by `acacia-tilemap2d-editor` or
/// `acacia-tilemap3d-editor` into `EditorRegistry`.
pub struct TilemapDimensionHandler {
    pub dimension: TilemapDimension,
    pub component_key: &'static str,
    pub tile_data_extension: &'static str,
    pub query_tile_data: fn(Option<&dyn LiveRouteServices>, &EditorHostRequest) -> EditorHostResponse,
    pub tileset_tiles: fn(&str, &EditorHostRequest, &mut dyn FnMut(FailedLoad)) -> EditorHostResponse,
}

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-tilemap-editor",
    dispatch,
    query,
};

const LIVE_HANDLER: PackageLiveRouteHandler = PackageLiveRouteHandler {
    package: "acacia-tilemap-editor",
    dispatch: dispatch_live,
};

/// The wire kind of the event a brush change raises.
const BRUSH_CHANGED: &str = "tilemapBrushChanged";

fn unknown(route: PackageRoute) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("Unknown tilemap operation '{}'.", route.operation),
    )
}

fn dimension_arg(request: &EditorHostRequest) -> Result<TilemapDimension, EditorHostResponse> {
    let raw = string_arg(request, "dimension")?;
    TilemapDimension::parse(&raw).ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Invalid tilemap dimension '{raw}': expected '2d' or '3d'."),
        )
    })
}

fn handler_for(dimension: TilemapDimension) -> Result<&'static TilemapDimensionHandler, EditorHostResponse> {
    acacia_editor_protocol::editor_registry()
        .entries::<TilemapDimensionHandler>()
        .iter()
        .find(|handler| handler.dimension == dimension)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("No tilemap {dimension} editor handler is registered"),
            )
        })
}

fn query(
    snapshot: &EditorPanelSnapshot,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match TilemapRoute::from_operation(route.operation)? {
        TilemapRoute::TileDataQuery => Some(match dimension_arg(request).and_then(handler_for) {
            Ok(handler) => (handler.query_tile_data)(None, request),
            Err(response) => response,
        }),
        TilemapRoute::AssetsTilesetGetTiles => Some(match dimension_arg(request).and_then(handler_for) {
            Ok(handler) => (handler.tileset_tiles)(&snapshot.project_path, request, &mut |_| {}),
            Err(response) => response,
        }),
        TilemapRoute::ResolveTileDataPath
        | TilemapRoute::BrushGetState
        | TilemapRoute::BrushSetState
        | TilemapRoute::BrushChanged => None,
    }
}

fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(operation) = TilemapRoute::from_operation(route.operation) else {
        return unknown(route);
    };
    match operation {
        TilemapRoute::TileDataQuery => match dimension_arg(request).and_then(handler_for) {
            Ok(handler) => (handler.query_tile_data)(None, request),
            Err(response) => response,
        },
        TilemapRoute::ResolveTileDataPath => {
            let handler = match dimension_arg(request).and_then(handler_for) {
                Ok(handler) => handler,
                Err(response) => return response,
            };
            let stem = match string_arg(request, "stem") {
                Ok(stem) => stem,
                Err(response) => return response,
            };
            match session.resolve_tilemap_data_path(&stem, handler.component_key, handler.tile_data_extension) {
                Ok(path) => EditorHostResponse::success(Some(path.into())),
                Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
            }
        }
        TilemapRoute::AssetsTilesetGetTiles => match dimension_arg(request).and_then(handler_for) {
            Ok(handler) => {
                let mut failed_loads = Vec::new();
                let response =
                    (handler.tileset_tiles)(session.project_path(), request, &mut |failed| failed_loads.push(failed));
                for failed in failed_loads {
                    session.editor_state().report_failed_load(failed);
                }
                response
            }
            Err(response) => response,
        },
        TilemapRoute::BrushGetState | TilemapRoute::BrushSetState | TilemapRoute::BrushChanged => {
            EditorHostResponse::error(
                EditorHostErrorKind::State,
                "The tilemap brush requires a live editor session",
            )
        }
    }
}

fn dispatch_brush(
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
        return EditorHostResponse::error(EditorHostErrorKind::State, "The tilemap brush handler is not loaded.");
    }
    response
}

/// The brush and tile-data routes reach the live host services; the others
/// go to the session handler, as in a bare session.
fn dispatch_live(
    services: &dyn LiveRouteServices,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let operation = TilemapRoute::from_operation(route.operation)?;
    match operation {
        TilemapRoute::TileDataQuery => Some(match dimension_arg(request).and_then(handler_for) {
            Ok(handler) => (handler.query_tile_data)(Some(services), request),
            Err(response) => response,
        }),
        TilemapRoute::BrushChanged => Some(services.notify_tool_event(BRUSH_CHANGED, true)),
        TilemapRoute::BrushGetState | TilemapRoute::BrushSetState => Some(dispatch_brush(
            services,
            request,
            operation == TilemapRoute::BrushSetState,
        )),
        TilemapRoute::ResolveTileDataPath | TilemapRoute::AssetsTilesetGetTiles => None,
    }
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

#[cfg(test)]
pub(crate) use tests::register_test_handlers;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
    registry.add(LIVE_HANDLER);
}

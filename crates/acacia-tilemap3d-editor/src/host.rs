//! Registers the 3D tilemap dimension handler for `acacia-tilemap-editor` and
//! answers the 3D-only `Tileset3D.FromSelectedModel` route.

use acacia_editor::host::package_routes::{PackageRouteHandler, no_query};
#[cfg(feature = "world-view")]
use acacia_editor::host::route_args::string_arg;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::PackageRoute};
use acacia_tilemap_editor::dimension::TilemapDimension;
use acacia_tilemap_editor::host::TilemapDimensionHandler;

use crate::routes::Tilemap3DRoute;
use crate::{tile_data, tileset_tiles};

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-tilemap3d",
    dispatch,
    query: no_query,
};

const DIMENSION_HANDLER: TilemapDimensionHandler = TilemapDimensionHandler {
    dimension: TilemapDimension::D3,
    component_key: "acacia.tilemap.Tilemap3D",
    tile_data_extension: "acaciadata",
    query_tile_data: tile_data::answer,
    tileset_tiles: tileset_tiles::answer,
};

fn unknown(route: PackageRoute) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("Unknown tilemap3d operation '{}'.", route.operation),
    )
}

fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(operation) = Tilemap3DRoute::from_operation(route.operation) else {
        return unknown(route);
    };
    match operation {
        Tilemap3DRoute::Tileset3DFromSelectedModel => from_selected_model(session, request),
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

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
    registry.add(DIMENSION_HANDLER);
}

use acacia_editor_protocol::routes::RouteRequirement;

const TILEMAP_PACKAGES: &[&str] = &["acacia-tilemap", "acacia-tilemap3d"];

acacia_editor_protocol::route_group! {
    pub enum TilemapRoute in "acacia-tilemap-editor";
    pub static ROUTES;
    EDITOR_SESSION_TILE_DATA_QUERY => TileDataQuery {
        api: "Acacia.Editor.Session.TileData.Query",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Encoded JSON operation result for 2D or 3D tile data.",
        arguments: [
            ("dimension", "\"2d\" | \"3d\"", true, "Tilemap dimension."),
            ("request", "string", true, "Encoded bytes and typed operation."),
        ],
        result: "string",
        requirements: [RouteRequirement::AnyEnginePackage(TILEMAP_PACKAGES)],
        refresh: [],
        notes: ["Dispatches to the registered 2D or 3D tilemap editor handler."],
    }
    EDITOR_SESSION_TILEMAP_RESOLVE_TILE_DATA_PATH => ResolveTileDataPath {
        api: "Acacia.Editor.Session.Tilemap.ResolveTileDataPath",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Choose an unused tile data source path beside the saved active world.",
        arguments: [
            ("dimension", "\"2d\" | \"3d\"", true, "Tilemap dimension."),
            ("stem", "string", true, "Normalized tile data filename stem."),
        ],
        result: "string: project-relative tile data source path",
        requirements: [RouteRequirement::AnyEnginePackage(TILEMAP_PACKAGES)],
        refresh: [],
        notes: [
            "Checks persisted world identity and destination occupancy without mutating the project.",
        ],
    }
    EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE => BrushGetState {
        api: "Acacia.Editor.Session.TilemapBrush.GetState",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "object: shared brush state, with optional dimension transform.",
        arguments: [
            ("dimension", "\"2d\" | \"3d\"", false, "Optional dimension whose transform state is included."),
        ],
        result: "object: shared brush state",
        requirements: [RouteRequirement::AnyEnginePackage(TILEMAP_PACKAGES)],
        refresh: [],
        notes: ["The engine paint tools and both language facades share one session brush."],
    }
    EDITOR_SESSION_TILEMAP_BRUSH_SET_STATE => BrushSetState {
        api: "Acacia.Editor.Session.TilemapBrush.SetState",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "object: updated shared brush state, with optional dimension transform.",
        arguments: [
            (
                "state",
                "object",
                true,
                "Typed tile, mode, auto-tile set, terrain and optional transform state."
            ),
            ("dimension", "\"2d\" | \"3d\"", false, "Optional dimension whose transform state is updated."),
        ],
        result: "object: updated shared brush state",
        requirements: [RouteRequirement::AnyEnginePackage(TILEMAP_PACKAGES)],
        refresh: [],
        notes: ["The engine paint tools and both language facades share one session brush."],
    }
    EDITOR_SESSION_TILEMAP_BRUSH_CHANGED => BrushChanged {
        api: "Acacia.Editor.Session.TilemapBrush.Changed",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Queue a brush-state notification from the engine paint tools.",
        arguments: [],
        result: "command result",
        requirements: [RouteRequirement::AnyEnginePackage(TILEMAP_PACKAGES)],
        refresh: [],
        notes: ["The engine paint tools and both language facades share one session brush."],
    }
    EDITOR_SESSION_TILESET_GET_TILES => AssetsTilesetGetTiles {
        api: "Acacia.Editor.Session.Tileset.GetTiles",
        kind: Query,
        scope: Session,
        agent: true,
        description: "JSON tileset metadata and tiles for 2D or 3D tilesets.",
        arguments: [
            ("dimension", "\"2d\" | \"3d\"", true, "Tilemap dimension."),
            ("id", "string", true, "Imported tileset asset id."),
        ],
        result: "string",
        requirements: [RouteRequirement::AnyEnginePackage(TILEMAP_PACKAGES)],
        refresh: [],
        notes: ["Dispatches to the registered 2D or 3D tilemap editor handler."],
    }
}

/// How many of `ROUTES`, the authoring routes, come before the tileset asset
/// route.
#[cfg(feature = "routes")]
const AUTHORING_ROUTES: usize = 5;

#[cfg(feature = "routes")]
const AUTHORING_ROUTE_GROUP: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 25,
        routes: ROUTES.split_at(AUTHORING_ROUTES).0,
    };

#[cfg(feature = "routes")]
const ASSET_ROUTE_GROUP: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 75,
        routes: ROUTES.split_at(AUTHORING_ROUTES).1,
    };

#[cfg(feature = "routes")]
pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(AUTHORING_ROUTE_GROUP);
    registry.add(ASSET_ROUTE_GROUP);
}

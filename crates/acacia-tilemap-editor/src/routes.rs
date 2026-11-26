acacia_editor_protocol::route_group! {
    pub enum Tilemap3DRoute;
    pub static ROUTES;
    TILEMAP3D_TILE_DATA_QUERY => TileDataQuery {
        api: "Acacia.Editor.Authoring.TileData3D.Query",
        kind: Query,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "TileDataQuery" })),
        description: "Encoded JSON operation result.",
        arguments: [("request", "string", true, "Encoded bytes and typed operation.")],
        result: "string",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Uses the engine Tilemap3D implementation."],
    }
    TILEMAP3D_RESOLVE_TILE_DATA_PATH => ResolveTileDataPath {
        api: "Acacia.Editor.Authoring.Tilemap3D.ResolveTileDataPath",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "ResolveTileDataPath" })),
        description: "Choose an unused tile data source path beside the saved active world.",
        arguments: [("stem", "string", true, "Normalized tile data filename stem.")],
        result: "string: project-relative tile data source path",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Checks persisted world identity and registered or physical destination occupancy without mutating the project."],
    }
    TILEMAP3D_BRUSH_GET_STATE => BrushGetState {
        api: "Acacia.Editor.Authoring.Tilemap3DBrush.GetState",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "BrushGetState" })),
        description: "object: shared brush state.",
        arguments: [],
        result: "object: shared brush state",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["The engine paint tool and both language facades share one session brush."],
    }
    TILEMAP3D_BRUSH_SET_STATE => BrushSetState {
        api: "Acacia.Editor.Authoring.Tilemap3DBrush.SetState",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "BrushSetState" })),
        description: "object: updated shared brush state.",
        arguments: [("state", "object", true, "Typed tile, orientation, mode and floor state.")],
        result: "object: updated shared brush state",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["The engine paint tool and both language facades share one session brush."],
    }
    TILEMAP3D_BRUSH_CHANGED => BrushChanged {
        api: "Acacia.Editor.Authoring.Tilemap3DBrush.Changed",
        kind: Command,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "BrushChanged" })),
        description: "Queue a brush-state notification from the engine paint tool.",
        arguments: [],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["The engine paint tool and both language facades share one session brush."],
    }
}

/// How many of `ROUTES`, the tile data routes, come before the brush routes.
const TILE_DATA_ROUTES: usize = 2;

// The tile data routes stand between the authoring group's editor tool routes
// and the Tileset3D route, and the brush routes after it, where they stood
// before they moved here, so the registry keeps its order.
#[cfg(feature = "routes")]
#[linkme::distributed_slice(acacia_editor_protocol::routes::PACKAGE_ROUTE_GROUPS)]
static TILE_DATA_ROUTE_GROUP: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 25,
        routes: ROUTES.split_at(TILE_DATA_ROUTES).0,
    };

#[cfg(feature = "routes")]
#[linkme::distributed_slice(acacia_editor_protocol::routes::PACKAGE_ROUTE_GROUPS)]
static BRUSH_ROUTE_GROUP: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 27,
        routes: ROUTES.split_at(TILE_DATA_ROUTES).1,
    };

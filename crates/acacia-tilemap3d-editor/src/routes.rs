acacia_editor_protocol::route_group! {
    pub enum Tilemap3DRoute;
    pub static ROUTES;
    EDITOR_SESSION_TILE_DATA3D_QUERY => TileDataQuery {
        api: "Acacia.Editor.Session.TileData3D.Query",
        kind: Query,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "TileDataQuery" })),
        description: "Encoded JSON operation result.",
        arguments: [("request", "string", true, "Encoded bytes and typed operation.")],
        result: "string",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Uses the engine Tilemap3D implementation."],
    }
    EDITOR_SESSION_TILEMAP3D_RESOLVE_TILE_DATA_PATH => ResolveTileDataPath {
        api: "Acacia.Editor.Session.Tilemap3D.ResolveTileDataPath",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "ResolveTileDataPath" })),
        description: "Choose an unused tile data source path beside the saved active world.",
        arguments: [("stem", "string", true, "Normalized tile data filename stem.")],
        result: "string: project-relative tile data source path",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Checks persisted world identity and registered or physical destination occupancy without mutating the project."],
    }
    EDITOR_SESSION_TILESET3D_FROM_SELECTED_MODEL => Tileset3DFromSelectedModel {
        api: "Acacia.Editor.Session.Tileset3D.FromSelectedModel",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "Tileset3DFromSelectedModel" })),
        description: "Build Tileset3D source from the selected imported model, one tile per mesh node.",
        arguments: [("collision", "string", true, "box, mesh or none; collision uses the transformed tile parts.")],
        result: "object: { path, source }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Reads the imported model's canonical node hierarchy. The caller writes the returned source through Session.Assets.WriteBytes."],
    }
    EDITOR_SESSION_TILEMAP3D_BRUSH_GET_STATE => BrushGetState {
        api: "Acacia.Editor.Session.Tilemap3DBrush.GetState",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "BrushGetState" })),
        description: "object: shared brush state.",
        arguments: [],
        result: "object: shared brush state",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["The engine paint tool and both language facades share one session brush."],
    }
    EDITOR_SESSION_TILEMAP3D_BRUSH_SET_STATE => BrushSetState {
        api: "Acacia.Editor.Session.Tilemap3DBrush.SetState",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "BrushSetState" })),
        description: "object: updated shared brush state.",
        arguments: [("state", "object", true, "Typed tile, orientation, mode and floor state.")],
        result: "object: updated shared brush state",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["The engine paint tool and both language facades share one session brush."],
    }
    EDITOR_SESSION_TILEMAP3D_BRUSH_CHANGED => BrushChanged {
        api: "Acacia.Editor.Session.Tilemap3DBrush.Changed",
        kind: Command,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "BrushChanged" })),
        description: "Queue a brush-state notification from the engine paint tool.",
        arguments: [],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["The engine paint tool and both language facades share one session brush."],
    }
    EDITOR_SESSION_TILESET3D_GET_TILES => AssetsTileset3DGetTiles {
        api: "Acacia.Editor.Session.Tileset3D.GetTiles",
        kind: Query,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-tilemap3d", operation: "AssetsTileset3DGetTiles" })),
        description: "JSON tiles with validated mesh parts.",
        arguments: [("id", "string", true, "Imported tileset asset id.")],
        result: "string",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Uses the engine Tilemap3D implementation."],
    }
}

/// How many of `ROUTES`, the authoring routes, come before the tileset asset
/// route.
#[cfg(feature = "routes")]
const AUTHORING_ROUTES: usize = 6;

// The authoring routes stand after the authoring group's editor tool routes,
// and the tileset asset route after the asset editing routes, where they
// stood before they moved here, so the registry keeps its order.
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
    #[cfg(feature = "routes")]
    registry.add(AUTHORING_ROUTE_GROUP);
    #[cfg(feature = "routes")]
    registry.add(ASSET_ROUTE_GROUP);
}

acacia_editor_protocol::route_group! {
    pub enum Terrain2DRoute;
    pub static ROUTES;
    EDITOR_SESSION_SHAPE_OUTLINE_COMPUTE => ShapeOutlineCompute {
        api: "Acacia.Editor.Session.ShapeOutline.Compute",
        kind: Query,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-terrain2d", operation: "ShapeOutlineCompute" })),
        description: "Flatten a shape into a normalized outline.",
        arguments: [
            ("points", "list<object>", true, "Shape points with position, left_tangent, right_tangent, mode, height, sprite_variant and corner."),
            ("openEnded", "bool", true, "Whether the shape is open."),
            ("detail", "i32", true, "Samples per curved segment, clamped to 1 through 64."),
        ],
        result: "list<vec2>",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SHAPE_OUTLINE_EVALUATE => ShapeOutlineEvaluate {
        api: "Acacia.Editor.Session.ShapeOutline.Evaluate",
        kind: Query,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-terrain2d", operation: "ShapeOutlineEvaluate" })),
        description: "Evaluate a shape segment.",
        arguments: [
            ("points", "list<object>", true, "Shape points with position, left_tangent, right_tangent, mode, height, sprite_variant and corner."),
            ("openEnded", "bool", true, "Whether the shape is open."),
            ("segment", "u32", true, "Segment index in the original point order."),
            ("t", "f32", true, "Finite curve parameter, clamped to zero through one."),
        ],
        result: "vec2",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SHAPE_OUTLINE_FIND_NEAREST => ShapeOutlineFindNearest {
        api: "Acacia.Editor.Session.ShapeOutline.FindNearest",
        kind: Query,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-terrain2d", operation: "ShapeOutlineFindNearest" })),
        description: "Find the nearest point on a shape.",
        arguments: [
            ("points", "list<object>", true, "Shape points with position, left_tangent, right_tangent, mode, height, sprite_variant and corner."),
            ("openEnded", "bool", true, "Whether the shape is open."),
            ("detail", "i32", true, "Samples per curved segment, clamped to 1 through 64."),
            ("position", "vec2", true, "Finite local query position."),
        ],
        result: "object: { found, segment, t, distance }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SHAPE_OUTLINE_SPLIT => ShapeOutlineSplit {
        api: "Acacia.Editor.Session.ShapeOutline.Split",
        kind: Query,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-terrain2d", operation: "ShapeOutlineSplit" })),
        description: "Split a segment without changing its curve.",
        arguments: [
            ("start", "object", true, "Starting ShapePoint."),
            ("end", "object", true, "Ending ShapePoint."),
            ("t", "f32", true, "Finite split parameter, clamped to zero through one."),
        ],
        result: "list<object>: updated start, inserted point, updated end",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SHAPE_OUTLINE_IS_CLOCKWISE => ShapeOutlineIsClockwise {
        api: "Acacia.Editor.Session.ShapeOutline.IsClockwise",
        kind: Query,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-terrain2d", operation: "ShapeOutlineIsClockwise" })),
        description: "Test the winding of a closed outline.",
        arguments: [
            ("outline", "list<vec2>", true, "Finite local outline vertices."),
        ],
        result: "bool",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE => ShapeToolGetState {
        api: "Acacia.Editor.Session.Terrain2DShapeTool.GetState",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-terrain2d", operation: "ShapeToolGetState" })),
        description: "Read the active Terrain2D shape tool and selected point indices.",
        arguments: [

        ],
        result: "object: { active, selectedPoints }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Requires the live editor's engine-shipped shape tool."],
    }
    EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT => ShapeToolSetSelectedPoint {
        api: "Acacia.Editor.Session.Terrain2DShapeTool.SetSelectedPoint",
        kind: Command,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-terrain2d", operation: "ShapeToolSetSelectedPoint" })),
        description: "Edit one selected terrain point through the active tool and its undo scope.",
        arguments: [
            ("index", "u32", true, "Selected point index."),
            ("point", "object", true, "ShapePoint in the shape's local space."),
        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::World, acacia_editor_protocol::routes::RefreshTarget::Inspector, acacia_editor_protocol::routes::RefreshTarget::Viewport, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: ["Requires the live editor's engine-shipped shape tool."],
    }
    EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SELECTION_CHANGED => ShapeToolSelectionChanged {
        api: "Acacia.Editor.Session.Terrain2DShapeTool.SelectionChanged",
        kind: Command,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-terrain2d", operation: "ShapeToolSelectionChanged" })),
        description: "Queue a point-selection notification from the engine tool.",
        arguments: [

        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Requires the live editor's engine-shipped shape tool."],
    }
}

// Between the authoring group's head and the editor tool routes, where these
// routes stood before they moved here, so the registry keeps its order.
#[cfg(feature = "routes")]
const PACKAGE_ROUTES: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 22,
        routes: ROUTES,
    };

#[cfg(feature = "routes")]
pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "routes")]
    registry.add(PACKAGE_ROUTES);
}

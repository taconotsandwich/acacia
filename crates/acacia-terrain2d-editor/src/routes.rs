acacia_editor_protocol::route_group! {
    pub enum Terrain2DRoute in "acacia-terrain2d";
    pub static ROUTES;
    EDITOR_SESSION_SHAPE_OUTLINE_COMPUTE => ShapeOutlineCompute {
        api: "Acacia.Editor.Session.ShapeOutline.Compute",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Flatten a shape into a normalized outline.",
        arguments: [
            ("points", "list<object>", true, "Shape points with position, left_tangent, right_tangent, mode, height, sprite_variant and corner."),
            ("openEnded", "bool", true, "Whether the shape is open."),
            ("detail", "i32", true, "Samples per curved segment, clamped to 1 through 64."),
        ],
        result: "list<vec2>",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SHAPE_OUTLINE_EVALUATE => ShapeOutlineEvaluate {
        api: "Acacia.Editor.Session.ShapeOutline.Evaluate",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Evaluate a shape segment.",
        arguments: [
            ("points", "list<object>", true, "Shape points with position, left_tangent, right_tangent, mode, height, sprite_variant and corner."),
            ("openEnded", "bool", true, "Whether the shape is open."),
            ("segment", "u32", true, "Segment index in the original point order."),
            ("t", "f32", true, "Finite curve parameter, clamped to zero through one."),
        ],
        result: "vec2",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SHAPE_OUTLINE_FIND_NEAREST => ShapeOutlineFindNearest {
        api: "Acacia.Editor.Session.ShapeOutline.FindNearest",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Find the nearest point on a shape.",
        arguments: [
            ("points", "list<object>", true, "Shape points with position, left_tangent, right_tangent, mode, height, sprite_variant and corner."),
            ("openEnded", "bool", true, "Whether the shape is open."),
            ("detail", "i32", true, "Samples per curved segment, clamped to 1 through 64."),
            ("position", "vec2", true, "Finite local query position."),
        ],
        result: "object: { found, segment, t, distance }",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SHAPE_OUTLINE_SPLIT => ShapeOutlineSplit {
        api: "Acacia.Editor.Session.ShapeOutline.Split",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Split a segment without changing its curve.",
        arguments: [
            ("start", "object", true, "Starting ShapePoint."),
            ("end", "object", true, "Ending ShapePoint."),
            ("t", "f32", true, "Finite split parameter, clamped to zero through one."),
        ],
        result: "list<object>: updated start, inserted point, updated end",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SHAPE_OUTLINE_IS_CLOCKWISE => ShapeOutlineIsClockwise {
        api: "Acacia.Editor.Session.ShapeOutline.IsClockwise",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Test the winding of a closed outline.",
        arguments: [
            ("outline", "list<vec2>", true, "Finite local outline vertices."),
        ],
        result: "bool",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SPLINE2D_VALIDATE => Spline2DValidate {
        api: "Acacia.Editor.Session.Spline2D.Validate",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Check that 2D spline points are finite and few enough.",
        arguments: [
            ("points", "list<object>", true, "Spline points with position, in_tangent, out_tangent and mode."),
        ],
        result: "null",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SPLINE2D_LENGTH => Spline2DLength {
        api: "Acacia.Editor.Session.Spline2D.Length",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Measure the length of a 2D spline.",
        arguments: [
            ("points", "list<object>", true, "Spline points with position, in_tangent, out_tangent and mode."),
            ("closed", "bool", true, "Whether a segment joins the last point back to the first."),
        ],
        result: "f32",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SPLINE2D_SAMPLE => Spline2DSample {
        api: "Acacia.Editor.Session.Spline2D.Sample",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Sample a 2D spline at a fraction or a distance along it.",
        arguments: [
            ("points", "list<object>", true, "Spline points with position, in_tangent, out_tangent and mode."),
            ("closed", "bool", true, "Whether a segment joins the last point back to the first."),
            ("at", "f32", true, "Finite fraction, or distance when byDistance is set."),
            ("byDistance", "bool", true, "Whether at is a distance along the curve."),
        ],
        result: "object: { position, tangent, rotation }",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SPLINE2D_CLOSEST_POINT => Spline2DClosestPoint {
        api: "Acacia.Editor.Session.Spline2D.ClosestPoint",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Find the nearest place on a 2D spline.",
        arguments: [
            ("points", "list<object>", true, "Spline points with position, in_tangent, out_tangent and mode."),
            ("closed", "bool", true, "Whether a segment joins the last point back to the first."),
            ("position", "vec2", true, "Finite query position."),
        ],
        result: "object: { found, fraction, position, distance }",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_SPLINE2D_SPLIT => Spline2DSplit {
        api: "Acacia.Editor.Session.Spline2D.Split",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Insert a point into a 2D spline without changing its curve.",
        arguments: [
            ("points", "list<object>", true, "Spline points with position, in_tangent, out_tangent and mode."),
            ("closed", "bool", true, "Whether a segment joins the last point back to the first."),
            ("fraction", "f32", true, "Finite fraction to split at."),
        ],
        result: "list<object>: the split spline's points, empty when it cannot split",
        requirements: [],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE => ShapeToolGetState {
        api: "Acacia.Editor.Session.Terrain2DShapeTool.GetState",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Read the active Terrain2D shape tool and selected point indices.",
        arguments: [

        ],
        result: "object: { active, selectedPoints }",
        requirements: [],
        refresh: [],
        notes: ["Requires the live editor's engine-shipped shape tool."],
    }
    EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT => ShapeToolSetSelectedPoint {
        api: "Acacia.Editor.Session.Terrain2DShapeTool.SetSelectedPoint",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Edit one selected terrain point through the active tool and its undo scope.",
        arguments: [
            ("index", "u32", true, "Selected point index."),
            ("point", "object", true, "ShapePoint in the shape's local space."),
        ],
        result: "command result",
        requirements: [],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::World, acacia_editor_protocol::routes::RefreshTarget::Inspector, acacia_editor_protocol::routes::RefreshTarget::Viewport, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: ["Requires the live editor's engine-shipped shape tool."],
    }
    EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SELECTION_CHANGED => ShapeToolSelectionChanged {
        api: "Acacia.Editor.Session.Terrain2DShapeTool.SelectionChanged",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Queue a point-selection notification from the engine tool.",
        arguments: [

        ],
        result: "command result",
        requirements: [],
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

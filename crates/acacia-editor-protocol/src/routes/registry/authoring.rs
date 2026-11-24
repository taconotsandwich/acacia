route_group! {
    pub enum AuthoringRoute;
    pub static ROUTES;
    AUTHORING_NAVIGATION_BAKE => AuthoringNavigationBake {
        api: "Acacia.Editor.Authoring.Navigation.Bake",
        kind: Job,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::AuthoringNavigationBake)),
        description: "Bake a navmesh from triangle geometry and return the resulting mesh's polygon/vertex counts and bounds. A CPU bake that needs no active play session; requires a runtime backend with navigation support.",
        arguments: [
            ("vertices", "list<f64>", true, "Flat vertex positions as x, y, z triples (length divisible by 3)."),
            ("indices", "list<u64>", true, "Triangle indices into vertices (3 per triangle)."),
            ("cellSize", "f64", false, "Horizontal voxel size (default 0.3)."),
            ("cellHeight", "f64", false, "Vertical voxel size (default 0.2)."),
            ("agentRadius", "f64", false, "Agent radius (default 0.5)."),
            ("agentHeight", "f64", false, "Agent height (default 2.0)."),
            ("agentStepHeight", "f64", false, "Max step height (default 0.4)."),
            ("agentMaxSlopeDegrees", "f64", false, "Max walkable slope in degrees (default 45)."),
            ("twoSided", "bool", false, "Treat both face windings as walkable (default false; set when input winding is inconsistent)."),
        ],
        result: "object { jobId: u64 | null, message: string, result?: { polygonCount, vertexCount, boundsMin, boundsMax } }",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::AnyEnginePackage(&["acacia-navigation2d", "acacia-navigation3d"])],
        refresh: [],
        notes: ["A running editor or headless session bakes in a play child of its own, one bake at a time, and answers at once with the job's id; follow it through Session.Jobs.List, where the finished job's result is the report. An agentic run waits for that job before it finishes and reports that result. A bare session with no background services bakes before it answers, with jobId null and the report as the result. Fails on malformed geometry (lengths not multiples of 3, out-of-range index) or when no navigation-capable runtime backend is installed."],
    }
    AUTHORING_SHADER_GRAPH_COMPILE => AuthoringShaderGraphCompile {
        api: "Acacia.Editor.Authoring.ShaderGraph.Compile",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::AuthoringShaderGraphCompile)),
        description: "Compile a shader node graph to a WGSL fragment shader. Each node evaluates to a vec4; the graph is the data model behind a visual shader editor and this is its codegen. Returns the generated WGSL source.",
        arguments: [
            ("nodes", "list<object>", true, "Graph nodes, each { id: u32, kind, ... }. kinds: 'color' {value:[r,g,b,a]}, 'scalar' {value}, 'uv', 'add'/'multiply' {a,b}, 'mix' {a,b,t} (a/b/t are node ids)."),
            ("output", "u32", true, "Id of the node whose value the shader returns."),
        ],
        result: "string: the generated WGSL fragment shader",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-rendering")],
        refresh: [],
        notes: ["Errors on an unknown node kind, a missing referenced node, a cycle, or no output node."],
    }
    AUTHORING_SHAPE_OUTLINE_COMPUTE => AuthoringShapeOutlineCompute {
        api: "Acacia.Editor.Authoring.ShapeOutline.Compute",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::AuthoringShapeOutlineCompute)),
        description: "Flatten a shape into a normalized outline.",
        arguments: [
            ("points", "list<object>", true, "Shape points with position, left_tangent, right_tangent, mode, height, sprite_variant and corner."),
            ("openEnded", "bool", true, "Whether the shape is open."),
            ("detail", "i32", true, "Samples per curved segment, clamped to 1 through 64."),
        ],
        result: "list<vec2>",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    AUTHORING_SHAPE_OUTLINE_EVALUATE => AuthoringShapeOutlineEvaluate {
        api: "Acacia.Editor.Authoring.ShapeOutline.Evaluate",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::AuthoringShapeOutlineEvaluate)),
        description: "Evaluate a shape segment.",
        arguments: [
            ("points", "list<object>", true, "Shape points with position, left_tangent, right_tangent, mode, height, sprite_variant and corner."),
            ("openEnded", "bool", true, "Whether the shape is open."),
            ("segment", "u32", true, "Segment index in the original point order."),
            ("t", "f32", true, "Finite curve parameter, clamped to zero through one."),
        ],
        result: "vec2",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    AUTHORING_SHAPE_OUTLINE_FIND_NEAREST => AuthoringShapeOutlineFindNearest {
        api: "Acacia.Editor.Authoring.ShapeOutline.FindNearest",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::AuthoringShapeOutlineFindNearest)),
        description: "Find the nearest point on a shape.",
        arguments: [
            ("points", "list<object>", true, "Shape points with position, left_tangent, right_tangent, mode, height, sprite_variant and corner."),
            ("openEnded", "bool", true, "Whether the shape is open."),
            ("detail", "i32", true, "Samples per curved segment, clamped to 1 through 64."),
            ("position", "vec2", true, "Finite local query position."),
        ],
        result: "object: { found, segment, t, distance }",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    AUTHORING_SHAPE_OUTLINE_SPLIT => AuthoringShapeOutlineSplit {
        api: "Acacia.Editor.Authoring.ShapeOutline.Split",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::AuthoringShapeOutlineSplit)),
        description: "Split a segment without changing its curve.",
        arguments: [
            ("start", "object", true, "Starting ShapePoint."),
            ("end", "object", true, "Ending ShapePoint."),
            ("t", "f32", true, "Finite split parameter, clamped to zero through one."),
        ],
        result: "list<object>: updated start, inserted point, updated end",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    AUTHORING_SHAPE_OUTLINE_IS_CLOCKWISE => AuthoringShapeOutlineIsClockwise {
        api: "Acacia.Editor.Authoring.ShapeOutline.IsClockwise",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::AuthoringShapeOutlineIsClockwise)),
        description: "Test the winding of a closed outline.",
        arguments: [
            ("outline", "list<vec2>", true, "Finite local outline vertices."),
        ],
        result: "bool",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Pure geometry using the same implementation as the runtime; no play session is needed."],
    }
    TERRAIN2D_SHAPE_TOOL_GET_STATE => Terrain2DShapeToolGetState {
        api: "Acacia.Editor.Authoring.Terrain2DShapeTool.GetState",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::Terrain2DShapeToolGetState)),
        description: "Read the active Terrain2D shape tool and selected point indices.",
        arguments: [

        ],
        result: "object: { active, selectedPoints }",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Requires the live editor's engine-shipped shape tool."],
    }
    TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT => Terrain2DShapeToolSetSelectedPoint {
        api: "Acacia.Editor.Authoring.Terrain2DShapeTool.SetSelectedPoint",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::Terrain2DShapeToolSetSelectedPoint)),
        description: "Edit one selected terrain point through the active tool and its undo scope.",
        arguments: [
            ("index", "u32", true, "Selected point index."),
            ("point", "object", true, "ShapePoint in the shape's local space."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::Viewport, crate::routes::RefreshTarget::History],
        notes: ["Requires the live editor's engine-shipped shape tool."],
    }
    TERRAIN2D_SHAPE_TOOL_SELECTION_CHANGED => Terrain2DShapeToolSelectionChanged {
        api: "Acacia.Editor.Authoring.Terrain2DShapeTool.SelectionChanged",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::Terrain2DShapeToolSelectionChanged)),
        description: "Queue a point-selection notification from the engine tool.",
        arguments: [

        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-terrain2d")],
        refresh: [],
        notes: ["Requires the live editor's engine-shipped shape tool."],
    }
    AUTHORING_EDITOR_TOOLS_SET_ACTIVE => AuthoringEditorToolsSetActive {
        api: "Acacia.Editor.Authoring.EditorTools.SetActive",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::AuthoringEditorToolsSetActive)),
        description: "Make a viewport tool active: a built-in tool (select, move, rotate, scale) or a tool an editor plugin declares. Undo returns to the previous tool.",
        arguments: [
            ("tool", "string", true, "Tool id."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Viewport, crate::routes::RefreshTarget::History],
        notes: ["Fails without changing the active tool when the id is unknown, or when the tool targets a component no selected node holds. A declared tool's OnActivated runs on the next editor frame."],
    }
    VIEWPORTS_VIEWPORT_SNAP_SETTINGS => ViewportsViewportSnapSettings {
        api: "Acacia.Editor.Viewports.Viewport.SnapSettings",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::ViewportsViewportSnapSettings)),
        description: "Read or set the world viewport's authoring snap settings for this editor session.",
        arguments: [
            ("id", "string", true, "World viewport id: world."),
            ("value", "object", false, "SnapSettings: enabled, moveStep, rotateDegrees and scaleStep. Steps must be finite and positive."),
        ],
        result: "object SnapSettings",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Viewport],
        notes: ["Snap preferences are session presentation state, not world edits or undo operations."],
    }
    VIEWPORTS_VIEWPORT_ACTIVE_TOOL => ViewportsViewportActiveTool {
        api: "Acacia.Editor.Viewports.Viewport.ActiveTool",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::ViewportsViewportActiveTool)),
        description: "Read or set the session's active viewport tool.",
        arguments: [
            ("id", "string", true, "Viewport id."),
            ("value", "string", false, "Tool id to activate; omitted reads the active tool."),
        ],
        result: "string: active tool id, or command result when setting",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Viewport, crate::routes::RefreshTarget::History],
        notes: ["Refuses unknown tools and tools unavailable for the current selection. Live activation also checks dimensions and IsAvailable before changing tools."],
    }

    TILEMAP3D_TILE_DATA_QUERY => Tilemap3DTileDataQuery {
        api: "Acacia.Editor.Authoring.TileData3D.Query",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::Tilemap3DTileDataQuery)),
        description: "Encoded JSON operation result.",
        arguments: [("request", "string", true, "Encoded bytes and typed operation.")],
        result: "string",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Uses the engine Tilemap3D implementation."],
    }

    TILEMAP3D_RESOLVE_TILE_DATA_PATH => Tilemap3DResolveTileDataPath {
        api: "Acacia.Editor.Authoring.Tilemap3D.ResolveTileDataPath",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::Tilemap3DResolveTileDataPath)),
        description: "Choose an unused tile data source path beside the saved active world.",
        arguments: [("stem", "string", true, "Normalized tile data filename stem.")],
        result: "string: project-relative tile data source path",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Checks persisted world identity and registered or physical destination occupancy without mutating the project."],
    }

    TILESET3D_FROM_SELECTED_MODEL => Tileset3DFromSelectedModel {
        api: "Acacia.Editor.Authoring.Tileset3D.FromSelectedModel",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::Tileset3DFromSelectedModel)),
        description: "Build Tileset3D source from the selected imported model, one tile per mesh node.",
        arguments: [("collision", "string", true, "box, mesh or none; collision uses the transformed tile parts.")],
        result: "object: { path, source }",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Reads the imported model's canonical node hierarchy. The caller writes the returned source through EditorAssets.WriteBytes."],
    }

    TILEMAP3D_BRUSH_GET_STATE => Tilemap3DBrushGetState {
        api: "Acacia.Editor.Authoring.Tilemap3DBrush.GetState",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::Tilemap3DBrushGetState)),
        description: "object: shared brush state.",
        arguments: [],
        result: "object: shared brush state",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["The engine paint tool and both language facades share one session brush."],
    }

    TILEMAP3D_BRUSH_SET_STATE => Tilemap3DBrushSetState {
        api: "Acacia.Editor.Authoring.Tilemap3DBrush.SetState",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::Tilemap3DBrushSetState)),
        description: "object: updated shared brush state.",
        arguments: [("state", "object", true, "Typed tile, orientation, mode and floor state.")],
        result: "object: updated shared brush state",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["The engine paint tool and both language facades share one session brush."],
    }

    TILEMAP3D_BRUSH_CHANGED => Tilemap3DBrushChanged {
        api: "Acacia.Editor.Authoring.Tilemap3DBrush.Changed",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::Tilemap3DBrushChanged)),
        description: "Queue a brush-state notification from the engine paint tool.",
        arguments: [],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["The engine paint tool and both language facades share one session brush."],
    }
}

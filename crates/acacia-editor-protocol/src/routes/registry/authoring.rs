route_group! {
    pub enum AuthoringRoute;
    pub static ROUTES;
    AUTHORING_NAVIGATION_BAKE => AuthoringNavigationBake {
        api: "Acacia.Editor.Authoring.Navigation.Bake",
        kind: CommandValue,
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
        result: "object: { polygonCount, vertexCount, boundsMin, boundsMax }",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::AnyEnginePackage(&["acacia-navigation2d", "acacia-navigation3d"])],
        refresh: [],
        notes: ["Errors on malformed geometry (lengths not multiples of 3, out-of-range index) or when no navigation-capable runtime backend is installed."],
    }
    AUTHORING_LIGHTING_BAKE_PROBES => AuthoringLightingBakeProbes {
        api: "Acacia.Editor.Authoring.Lighting.BakeProbes",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Authoring(AuthoringRoute::AuthoringLightingBakeProbes)),
        description: "Bake diffuse light-probe irradiance from analytic lights: for each probe position, sum an ambient term, every directional light, and every point light (inverse-square with a smooth range cutoff). A CPU bake that needs no play session, render device or window.",
        arguments: [
            ("probes", "list<[f64;3]>", true, "Probe positions to bake, each a [x, y, z] world-space point."),
            ("ambient", "[f64;3]", false, "Constant ambient irradiance [r, g, b] added to every probe (default [0,0,0])."),
            ("directionalLights", "list<object>", false, "Directional lights, each { color: [r,g,b], intensity }."),
            ("pointLights", "list<object>", false, "Point lights, each { position: [x,y,z], color: [r,g,b], intensity, range }."),
        ],
        result: "list of { position: [x,y,z], irradiance: [r,g,b] }",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-rendering3d")],
        refresh: [],
        notes: ["Errors when 'probes' is missing or an entry is not a 3-number list."],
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
}

route_group! {
    pub enum AuthoringRoute;
    pub static ROUTES;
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
}

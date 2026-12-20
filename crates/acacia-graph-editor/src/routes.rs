const TRANSACTION_NOTE: &str = "Authored changes are validated and committed through one editor Graph transaction; this route accepts neither raw Graph documents nor source bytes.";

acacia_editor_protocol::route_group! {
    pub enum GraphRoute;
    pub static ROUTES;
    AUTHORING_SHADER_GRAPH_COMPILE => ShaderGraphCompile {
        api: "Acacia.Editor.Authoring.ShaderGraph.Compile",
        kind: Query,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "ShaderGraphCompile" })),
        description: "Compile a shader node graph to a WGSL fragment shader. Each node evaluates to a vec4; the graph is the data model behind a visual shader editor and this is its codegen. Returns the generated WGSL source.",
        arguments: [
            ("nodes", "list<object>", true, "Graph nodes, each { id: u32, kind, ... }. kinds: 'color' {value:[r,g,b,a]}, 'scalar' {value}, 'uv', 'add'/'multiply' {a,b}, 'mix' {a,b,t} (a/b/t are node ids)."),
            ("output", "u32", true, "Id of the node whose value the shader returns."),
        ],
        result: "string: the generated WGSL fragment shader",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-rendering")],
        refresh: [],
        notes: ["Errors on an unknown node kind, a missing referenced node, a cycle, or no output node."],
    }
    AUTHORING_GRAPH_CREATE_FROM_TEMPLATE => CreateFromTemplate {
        api: "Acacia.Editor.Authoring.Graph.CreateFromTemplate",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "CreateFromTemplate" })),
        description: "Create, import, select, and open an authored Graph asset from a template a graph domain's editor declares.",
        arguments: [
            ("template", "string", true, "Descriptor key of the template, such as acacia.shader.template.unlit."),
            ("name", "string", true, "Asset name created under assets/graphs."),
        ],
        result: "object: { assetId, snapshot }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: ["The created file is authored Graph source, never a runtime asset.", "Templates come from the editors of the project's enabled packages and its own editor code."],
    }
    AUTHORING_GRAPH_OPEN => Open {
        api: "Acacia.Editor.Authoring.Graph.Open",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Open" })),
        description: "Open an authored Graph source in the editor Graph session.",
        arguments: [
            ("asset", "string", true, "Asset UUID for an authored Graph source."),
        ],
        result: "Graph snapshot object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector],
        notes: ["Compiled runtime assets cannot be opened through this route."],
    }
    AUTHORING_GRAPH_RELOAD => Reload {
        api: "Acacia.Editor.Authoring.Graph.Reload",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Reload" })),
        description: "Reload the open Graph from disk after an external edit or conflict.",
        arguments: [],
        result: "Graph snapshot object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector],
        notes: ["Transient viewport and valid stable-ID selection state are preserved."],
    }
    AUTHORING_GRAPH_CLOSE => Close {
        api: "Acacia.Editor.Authoring.Graph.Close",
        kind: Command,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Close" })),
        description: "Close the current editor Graph session without modifying its asset.",
        arguments: [],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector],
        notes: ["This closes editor-owned authoring state only."],
    }
    AUTHORING_GRAPH_SNAPSHOT => Snapshot {
        api: "Acacia.Editor.Authoring.Graph.Snapshot",
        kind: Query,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Snapshot" })),
        description: "Read the current immutable Graph snapshot, view state, diagnostics, import status, and node creation options.",
        arguments: [],
        result: "Graph snapshot object, or null when no Graph is open",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [],
        notes: ["Reading this route never changes authoring or runtime state."],
    }
    AUTHORING_GRAPH_SELECT => Select {
        api: "Acacia.Editor.Authoring.Graph.Select",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Select" })),
        description: "Select, toggle, or clear an element in the open Graph view.",
        arguments: [
            ("kind", "string", false, "Element kind; required when id is supplied."),
            ("id", "string|null", false, "Stable element UUID; omit or pass null to clear selection."),
            ("additive", "bool", false, "Toggle without clearing the selection first."),
        ],
        result: "object: { pan, zoom, selection, primary }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector],
        notes: ["Selection is transient view state and never serializes the Graph."],
    }
    AUTHORING_GRAPH_CREATE_NODE => CreateNode {
        api: "Acacia.Editor.Authoring.Graph.CreateNode",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "CreateNode" })),
        description: "Create one node using a kind supplied by the open Graph domain.",
        arguments: [
            ("kind", "string", true, "Node kind key: one the graph domain's schema declares, or for a domain no editor declares, any descriptor key."),
            ("position", "[f64;2]", true, "Graph-space position."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_MOVE_NODE => MoveNode {
        api: "Acacia.Editor.Authoring.Graph.MoveNode",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "MoveNode" })),
        description: "Commit the final graph-space position of one node after a drag gesture.",
        arguments: [
            ("node", "string", true, "Stable node UUID."),
            ("position", "[f64;2]", true, "Final graph-space position."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE, "Interactive drag previews stay local; pointer release calls this route once."],
    }
    AUTHORING_GRAPH_DELETE_SELECTION => DeleteSelection {
        api: "Acacia.Editor.Authoring.Graph.DeleteSelection",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "DeleteSelection" })),
        description: "Delete the current stable-ID Graph selection atomically.",
        arguments: [],
        result: "Graph edit outcome object, or null when selection is empty",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_CONNECT_PORTS => ConnectPorts {
        api: "Acacia.Editor.Authoring.Graph.ConnectPorts",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "ConnectPorts" })),
        description: "Connect one output and one input port atomically.",
        arguments: [
            ("from", "string", true, "Stable UUID of either endpoint port."),
            ("to", "string", true, "Stable UUID of the other endpoint port."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_DISCONNECT_EDGE => DisconnectEdge {
        api: "Acacia.Editor.Authoring.Graph.DisconnectEdge",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "DisconnectEdge" })),
        description: "Disconnect one edge by stable ID.",
        arguments: [
            ("edge", "string", true, "Stable edge UUID."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_SET_NODE_PROPERTY => SetNodeProperty {
        api: "Acacia.Editor.Authoring.Graph.SetNodeProperty",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "SetNodeProperty" })),
        description: "Parse and commit one typed node property value.",
        arguments: [
            ("node", "string", true, "Stable node UUID."),
            ("property", "string", true, "Canonical property descriptor key."),
            ("value", "string", true, "Control text parsed using the existing value kind."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE, "Structured properties require a dedicated typed editor control."],
    }
    AUTHORING_GRAPH_SET_VIEWPORT => SetViewport {
        api: "Acacia.Editor.Authoring.Graph.SetViewport",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "SetViewport" })),
        description: "Set transient pan and zoom for the open editor Graph view.",
        arguments: [
            ("pan", "[f64;2]", true, "View-space pan."),
            ("zoom", "f64", true, "Positive finite zoom."),
        ],
        result: "object: { pan, zoom, selection, primary }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph],
        notes: ["Viewport state never serializes the authored Graph."],
    }
    AUTHORING_GRAPH_FIND_DOCUMENT => FindDocument {
        api: "Acacia.Editor.Authoring.Graph.FindDocument",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "FindDocument" })),
        description: "Read a Graph document by its id, as saved, without opening it.",
        arguments: [
            ("graph", "string", true, "The id of the Graph document."),
        ],
        result: "object: { assetId, document }, or null when no Graph asset holds the document",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [],
        notes: ["Reads the project's sources, so a published snapshot cannot answer it."],
    }
    AUTHORING_GRAPH_REVEAL_NODE => RevealNode {
        api: "Acacia.Editor.Authoring.Graph.RevealNode",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "RevealNode" })),
        description: "Show a node of a Graph document: open the asset holding the document, stand in the node's region, select the node and frame it.",
        arguments: [
            ("graph", "string", true, "The id of the Graph document."),
            ("node", "string", true, "The id of the node."),
        ],
        result: "command result with a Graph snapshot value",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph],
        notes: ["Navigating changes transient editor view state only."],
    }
    AUTHORING_GRAPH_FRAME_SELECTION => FrameSelection {
        api: "Acacia.Editor.Authoring.Graph.FrameSelection",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "FrameSelection" })),
        description: "Frame the selected Graph elements, or the whole Graph when selection is empty.",
        arguments: [],
        result: "object: { pan, zoom, selection, primary }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph],
        notes: ["Framing changes transient editor view state only."],
    }
    AUTHORING_GRAPH_LIVE_STATE => LiveState {
        api: "Acacia.Editor.Authoring.Graph.LiveState",
        kind: CommandValue,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "LiveState",
                },
            ),
        ),
        description: "Read live runtime state of the open Graph from the active Play or remote inspection session.",
        arguments: [],
        result: "object: { active, frame, targets, target, pinnedTarget, stale, nodes, edges, diagnostic }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [],
        notes: [
            "Reads the active inspection transport, so a published snapshot cannot answer it.",
            "Returns inactive state outside Play/remote inspection or when no live adapter is registered.",
        ],
    }
    AUTHORING_GRAPH_SET_DEBUG_TARGET => SetDebugTarget {
        api: "Acacia.Editor.Authoring.Graph.SetDebugTarget",
        kind: Command,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "SetDebugTarget",
                },
            ),
        ),
        description: "Choose the running entity whose live state the Graph panel overlays, or clear to follow default.",
        arguments: [
            ("entity", "string|null", false, "Running entity UUID, or null/omitted to restore default selection."),
        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph],
        notes: ["Debug target selection is transient view state and never serializes the authored Graph."],
    }
}

const SHADER_ROUTES: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 20,
        routes: ROUTES.split_at(1).0,
    };

const PACKAGE_ROUTES: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 130,
        routes: ROUTES.split_at(1).1,
    };

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SHADER_ROUTES);
    registry.add(PACKAGE_ROUTES);
}

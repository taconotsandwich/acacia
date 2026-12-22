const TRANSACTION_NOTE: &str = "Authored changes are validated and committed through one editor Graph transaction; this route accepts neither raw Graph documents nor source bytes.";

acacia_editor_protocol::route_group! {
    pub enum GraphRoute;
    pub static ROUTES;
    AUTHORING_SHADER_GRAPH_COMPILE => ShaderGraphCompile {
        api: "Acacia.Editor.Authoring.ShaderGraph.Compile",
        kind: Query,
        scope: Session,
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
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "CreateFromTemplate" })),
        description: "Create, import, select, and open an authored Graph asset from a template a graph domain's editor declares.",
        arguments: [
            ("template", "string", true, "Descriptor key of the template, such as acacia.shader.template.unlit."),
            ("name", "string", true, "Asset name created under assets/graphs."),
        ],
        result: "object: { assetId, sessionId, snapshot }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: ["The created file is authored Graph source, never a runtime asset.", "Templates come from the editors of the project's enabled packages and its own editor code."],
    }
    AUTHORING_GRAPH_OPEN => Open {
        api: "Acacia.Editor.Authoring.Graph.Open",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Open" })),
        description: "Open an authored Graph source in the editor Graph session.",
        arguments: [
            ("asset", "string", true, "Asset UUID for an authored Graph source."),
        ],
        result: "Graph snapshot object with sessionId",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector],
        notes: ["Compiled runtime assets cannot be opened through this route."],
    }
    AUTHORING_GRAPH_OPEN_NEW => OpenNew {
        api: "Acacia.Editor.Authoring.Graph.OpenNew",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "OpenNew",
                },
            ),
        ),
        description: "Open an authored Graph source in a new concurrent editor Graph session.",
        arguments: [
            ("asset", "string", true, "Asset UUID for an authored Graph source."),
        ],
        result: "Graph snapshot object with sessionId",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [
            acacia_editor_protocol::routes::RefreshTarget::Assets,
            acacia_editor_protocol::routes::RefreshTarget::Graph,
            acacia_editor_protocol::routes::RefreshTarget::Inspector,
        ],
        notes: ["Keeps any already-open Graph sessions alive alongside the new session."],
    }
    AUTHORING_GRAPH_LIST_SESSIONS => ListSessions {
        api: "Acacia.Editor.Authoring.Graph.ListSessions",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "ListSessions",
                },
            ),
        ),
        description: "List all open editor Graph sessions and report which session is active.",
        arguments: [],
        result: "object: { activeSessionId, sessions }",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [],
        notes: ["Reading this route never changes authoring or runtime state."],
    }
    AUTHORING_GRAPH_SET_ACTIVE_SESSION => SetActiveSession {
        api: "Acacia.Editor.Authoring.Graph.SetActiveSession",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "SetActiveSession",
                },
            ),
        ),
        description: "Switch the active editor Graph session to an already-open session.",
        arguments: [
            ("session", "string", true, "Open graph session UUID to activate."),
        ],
        result: "Graph snapshot object with sessionId",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [
            acacia_editor_protocol::routes::RefreshTarget::Graph,
            acacia_editor_protocol::routes::RefreshTarget::Inspector,
        ],
        notes: ["Changing the active session never modifies any authored Graph."],
    }
    AUTHORING_GRAPH_EMBED_IN_WINDOW => EmbedInWindow {
        api: "Acacia.Editor.Authoring.Graph.EmbedInWindow",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "EmbedInWindow",
                },
            ),
        ),
        description: "Bind an open editor Graph session to a custom editor window and make it active.",
        arguments: [
            ("session", "string", true, "Open graph session UUID to embed."),
            ("window", "string", true, "Target editor window id."),
        ],
        result: "Graph snapshot object with sessionId",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [
            acacia_editor_protocol::routes::RefreshTarget::Graph,
            acacia_editor_protocol::routes::RefreshTarget::Dock,
        ],
        notes: ["Window embedding is transient editor state and never modifies the authored Graph."],
    }
    AUTHORING_GRAPH_RELOAD => Reload {
        api: "Acacia.Editor.Authoring.Graph.Reload",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Reload" })),
        description: "Reload the open Graph from disk after an external edit or conflict.",
        arguments: [
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph snapshot object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector],
        notes: ["Transient viewport and valid stable-ID selection state are preserved."],
    }
    AUTHORING_GRAPH_CLOSE => Close {
        api: "Acacia.Editor.Authoring.Graph.Close",
        kind: Command,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Close" })),
        description: "Close the current editor Graph session without modifying its asset.",
        arguments: [
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector],
        notes: ["This closes editor-owned authoring state only."],
    }
    AUTHORING_GRAPH_SNAPSHOT => Snapshot {
        api: "Acacia.Editor.Authoring.Graph.Snapshot",
        kind: Query,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Snapshot" })),
        description: "Read the current immutable Graph snapshot, view state, diagnostics, import status, and node creation options.",
        arguments: [
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph snapshot object, or null when no Graph is open",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [],
        notes: ["Reading this route never changes authoring or runtime state."],
    }
    AUTHORING_GRAPH_SELECT => Select {
        api: "Acacia.Editor.Authoring.Graph.Select",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "Select" })),
        description: "Select, toggle, or clear an element in the open Graph view.",
        arguments: [
            ("kind", "string", false, "Element kind; required when id is supplied."),
            ("id", "string|null", false, "Stable element UUID; omit or pass null to clear selection."),
            ("additive", "bool", false, "Toggle without clearing the selection first."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "object: { pan, zoom, selection, primary }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::Inspector],
        notes: ["Selection is transient view state and never serializes the Graph."],
    }
    AUTHORING_GRAPH_CREATE_NODE => CreateNode {
        api: "Acacia.Editor.Authoring.Graph.CreateNode",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "CreateNode" })),
        description: "Create one node using a kind supplied by the open Graph domain.",
        arguments: [
            ("kind", "string", true, "Node kind key: one the graph domain's schema declares, or for a domain no editor declares, any descriptor key."),
            ("position", "[f64;2]", true, "Graph-space position."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_MOVE_NODE => MoveNode {
        api: "Acacia.Editor.Authoring.Graph.MoveNode",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "MoveNode" })),
        description: "Commit the final graph-space position of one node after a drag gesture.",
        arguments: [
            ("node", "string", true, "Stable node UUID."),
            ("position", "[f64;2]", true, "Final graph-space position."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE, "Interactive drag previews stay local; pointer release calls this route once."],
    }
    AUTHORING_GRAPH_DELETE_SELECTION => DeleteSelection {
        api: "Acacia.Editor.Authoring.Graph.DeleteSelection",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "DeleteSelection" })),
        description: "Delete the current stable-ID Graph selection atomically.",
        arguments: [
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object, or null when selection is empty",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_CONNECT_PORTS => ConnectPorts {
        api: "Acacia.Editor.Authoring.Graph.ConnectPorts",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "ConnectPorts" })),
        description: "Connect one output and one input port atomically.",
        arguments: [
            ("from", "string", true, "Stable UUID of either endpoint port."),
            ("to", "string", true, "Stable UUID of the other endpoint port."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_DISCONNECT_EDGE => DisconnectEdge {
        api: "Acacia.Editor.Authoring.Graph.DisconnectEdge",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "DisconnectEdge" })),
        description: "Disconnect one edge by stable ID.",
        arguments: [
            ("edge", "string", true, "Stable edge UUID."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_SET_NODE_PROPERTY => SetNodeProperty {
        api: "Acacia.Editor.Authoring.Graph.SetNodeProperty",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "SetNodeProperty" })),
        description: "Parse and commit one typed node property value.",
        arguments: [
            ("node", "string", true, "Stable node UUID."),
            ("property", "string", true, "Canonical property descriptor key."),
            ("value", "string", true, "Control text parsed using the existing value kind."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets, acacia_editor_protocol::routes::RefreshTarget::Graph, acacia_editor_protocol::routes::RefreshTarget::History],
        notes: [TRANSACTION_NOTE, "Structured properties require a dedicated typed editor control."],
    }
    AUTHORING_GRAPH_SET_VIEWPORT => SetViewport {
        api: "Acacia.Editor.Authoring.Graph.SetViewport",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "SetViewport" })),
        description: "Set transient pan and zoom for the open editor Graph view.",
        arguments: [
            ("pan", "[f64;2]", true, "View-space pan."),
            ("zoom", "f64", true, "Positive finite zoom."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "object: { pan, zoom, selection, primary }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph],
        notes: ["Viewport state never serializes the authored Graph."],
    }
    AUTHORING_GRAPH_FIND_DOCUMENT => FindDocument {
        api: "Acacia.Editor.Authoring.Graph.FindDocument",
        kind: CommandValue,
        scope: Session,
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
        scope: Session,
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
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-graph", operation: "FrameSelection" })),
        description: "Frame the selected Graph elements, or the whole Graph when selection is empty.",
        arguments: [
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "object: { pan, zoom, selection, primary }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph],
        notes: ["Framing changes transient editor view state only."],
    }
    AUTHORING_GRAPH_LIVE_STATE => LiveState {
        api: "Acacia.Editor.Authoring.Graph.LiveState",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "LiveState",
                },
            ),
        ),
        description: "Read live runtime state of the open Graph from the active Play or remote inspection session.",
        arguments: [
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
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
        scope: Session,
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
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph],
        notes: ["Debug target selection is transient view state and never serializes the authored Graph."],
    }
    AUTHORING_GRAPH_ADD_VARIABLE => AddVariable {
        api: "Acacia.Editor.Authoring.Graph.AddVariable",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "AddVariable",
                },
            ),
        ),
        description: "Add a blackboard variable to the open Graph atomically.",
        arguments: [
            ("dataType", "string", true, "Canonical descriptor key of the variable data type."),
            ("name", "string|null", false, "Optional variable name; defaults to a unique schema name."),
            ("defaultValue", "string|null", false, "Optional default value text for the variable."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [
            acacia_editor_protocol::routes::RefreshTarget::Assets,
            acacia_editor_protocol::routes::RefreshTarget::Graph,
            acacia_editor_protocol::routes::RefreshTarget::Inspector,
            acacia_editor_protocol::routes::RefreshTarget::History,
        ],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_RENAME_VARIABLE => RenameVariable {
        api: "Acacia.Editor.Authoring.Graph.RenameVariable",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "RenameVariable",
                },
            ),
        ),
        description: "Rename one blackboard variable in the open Graph atomically.",
        arguments: [
            ("variable", "string", true, "Stable variable UUID."),
            ("name", "string", true, "New non-empty variable name."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [
            acacia_editor_protocol::routes::RefreshTarget::Assets,
            acacia_editor_protocol::routes::RefreshTarget::Graph,
            acacia_editor_protocol::routes::RefreshTarget::Inspector,
            acacia_editor_protocol::routes::RefreshTarget::History,
        ],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_SET_VARIABLE_DEFAULT => SetVariableDefault {
        api: "Acacia.Editor.Authoring.Graph.SetVariableDefault",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "SetVariableDefault",
                },
            ),
        ),
        description: "Set or clear the default value of a blackboard variable atomically.",
        arguments: [
            ("variable", "string", true, "Stable variable UUID."),
            ("value", "string|null", false, "Value text parsed by kind, or null to clear."),
            ("component", "u64|null", false, "Optional component index for vector/color defaults."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [
            acacia_editor_protocol::routes::RefreshTarget::Assets,
            acacia_editor_protocol::routes::RefreshTarget::Graph,
            acacia_editor_protocol::routes::RefreshTarget::Inspector,
            acacia_editor_protocol::routes::RefreshTarget::History,
        ],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_REMOVE_VARIABLE => RemoveVariable {
        api: "Acacia.Editor.Authoring.Graph.RemoveVariable",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "RemoveVariable",
                },
            ),
        ),
        description: "Remove a blackboard variable and clear references to it atomically.",
        arguments: [
            ("variable", "string", true, "Stable variable UUID."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "Graph edit outcome object",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [
            acacia_editor_protocol::routes::RefreshTarget::Assets,
            acacia_editor_protocol::routes::RefreshTarget::Graph,
            acacia_editor_protocol::routes::RefreshTarget::Inspector,
            acacia_editor_protocol::routes::RefreshTarget::History,
        ],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_CONTEXT_ACTIONS => ContextActions {
        api: "Acacia.Editor.Authoring.Graph.ContextActions",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "ContextActions",
                },
            ),
        ),
        description: "List domain context actions offered for a target in the open Graph.",
        arguments: [
            ("target", "object", true, "GraphContextTarget JSON object."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "list<object>: GraphContextAction entries",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [],
        notes: ["Reading this route never modifies the authored Graph."],
    }
    AUTHORING_GRAPH_EXECUTE_CONTEXT_ACTION => ExecuteContextAction {
        api: "Acacia.Editor.Authoring.Graph.ExecuteContextAction",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "ExecuteContextAction",
                },
            ),
        ),
        description: "Execute one domain context action and apply its commands atomically.",
        arguments: [
            ("action", "string", true, "Context action id returned by ContextActions."),
            ("target", "object", true, "GraphContextTarget JSON object."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "object: { edit, openAsset, revealNode, message }",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [
            acacia_editor_protocol::routes::RefreshTarget::Assets,
            acacia_editor_protocol::routes::RefreshTarget::Graph,
            acacia_editor_protocol::routes::RefreshTarget::Inspector,
            acacia_editor_protocol::routes::RefreshTarget::History,
        ],
        notes: [TRANSACTION_NOTE],
    }
    AUTHORING_GRAPH_SEARCH_ENTRIES => SearchEntries {
        api: "Acacia.Editor.Authoring.Graph.SearchEntries",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "SearchEntries",
                },
            ),
        ),
        description: "Query dynamic node search entries offered by the open Graph domain.",
        arguments: [
            ("query", "string", false, "Optional search text passed to the domain provider."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "list<object>: NodeKindDescriptor entries",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [],
        notes: ["Reading this route never modifies the authored Graph."],
    }
    AUTHORING_GRAPH_NODE_PREVIEWS => NodePreviews {
        api: "Acacia.Editor.Authoring.Graph.NodePreviews",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-graph",
                    operation: "NodePreviews",
                },
            ),
        ),
        description: "Query inline preview payloads for nodes in an open Graph session.",
        arguments: [
            ("nodes", "list<string>|null", false, "Optional node UUIDs; omit for preview nodes."),
            ("session", "string|null", false, "Open graph session UUID; omit for active session."),
        ],
        result: "list<object>: GraphNodePreviewAnswer entries",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-graph"),
        ],
        refresh: [],
        notes: ["Returns Unavailable payloads when no preview provider is registered."],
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

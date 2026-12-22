route_group! {
    pub enum WorldRoute;
    pub static ROUTES;
    EDITOR_SESSION_SELECTION_NODES => WorldSelectionNodes {
        api: "Acacia.Editor.Session.Selection.Nodes",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldSelectionNodes)),
        description: "Return selected world nodes.",
        arguments: [
        ],
        result: "list<string NodeId>",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_SELECTION_ACTIVE => WorldSelectionActive {
        api: "Acacia.Editor.Session.Selection.Active",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldSelectionActive)),
        description: "Return the active selected world node.",
        arguments: [
        ],
        result: "string NodeId | null",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_SELECTION_SET => WorldSelectionSet {
        api: "Acacia.Editor.Session.Selection.Set",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldSelectionSet)),
        description: "Set world-node selection.",
        arguments: [
            ("node", "string NodeId", false, "Node to select."),
            ("nodes", "list<string NodeId>", false, "Node list; first item becomes active."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Selection, crate::routes::RefreshTarget::Inspector],
        notes: ["node and nodes are mutually exclusive. Omitting both is a successful no-op; every supplied node id must be a non-empty string."],
    }
    EDITOR_SESSION_SELECTION_CLEAR => WorldSelectionClear {
        api: "Acacia.Editor.Session.Selection.Clear",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldSelectionClear)),
        description: "Clear world-node selection.",
        arguments: [
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Selection, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES => WorldWorldNodesGetRootNodes {
        api: "Acacia.Editor.Session.WorldNodes.GetRootNodes",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesGetRootNodes)),
        description: "List root world nodes.",
        arguments: [
        ],
        result: "list<WorldNodeInfo>",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_GET_CHILDREN => WorldWorldNodesGetChildren {
        api: "Acacia.Editor.Session.WorldNodes.GetChildren",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesGetChildren)),
        description: "List direct children for a world node.",
        arguments: [
            ("node", "string NodeId", true, "Parent node id."),
        ],
        result: "list<WorldNodeInfo>",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_GET_NODE => WorldWorldNodesGetNode {
        api: "Acacia.Editor.Session.WorldNodes.GetNode",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesGetNode)),
        description: "Get one world node by id.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
        ],
        result: "object WorldNodeInfo",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_RENAME => WorldWorldNodesRename {
        api: "Acacia.Editor.Session.WorldNodes.Rename",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesRename)),
        description: "Rename a world node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("name", "string", true, "New node name."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_CREATE_NODE => WorldWorldNodesCreateNode {
        api: "Acacia.Editor.Session.WorldNodes.CreateNode",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesCreateNode)),
        description: "Create a world node.",
        arguments: [
            ("options", "object { name?: string, parent?: string NodeId, transform?: NodePose3D, dimension: \"general\" | \"2d\" | \"3d\" }", true, "Structured create options. Omit 'parent' (or pass null) to create at the top level of the open node file; pass a node id to create under it (placement is deterministic and never depends on the current selection). 'dimension' is required and pins the new node's kind. A general node has no transform, so combining dimension='general' with a transform is an error."),
        ],
        result: "string NodeId | null",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_DUPLICATE => WorldWorldNodesDuplicate {
        api: "Acacia.Editor.Session.WorldNodes.Duplicate",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesDuplicate)),
        description: "Duplicate a world node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
        ],
        result: "string NodeId | null",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_DELETE => WorldWorldNodesDelete {
        api: "Acacia.Editor.Session.WorldNodes.Delete",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesDelete)),
        description: "Delete a world node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_REPARENT => WorldWorldNodesReparent {
        api: "Acacia.Editor.Session.WorldNodes.Reparent",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesReparent)),
        description: "Move a world node under a new parent or to root.",
        arguments: [
            ("node", "string NodeId", true, "Child node id."),
            ("newParent", "string NodeId | omitted", false, "New parent node id. Omit to move to root."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_REORDER => WorldWorldNodesReorder {
        api: "Acacia.Editor.Session.WorldNodes.Reorder",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesReorder)),
        description: "Set a world node sibling index.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("siblingIndex", "i32", true, "New sibling index."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_SET_ENABLED => WorldWorldNodesSetEnabled {
        api: "Acacia.Editor.Session.WorldNodes.SetEnabled",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesSetEnabled)),
        description: "Set world node enabled state.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("enabled", "bool", true, "New enabled state."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D => WorldWorldNodesGetTransform2D {
        api: "Acacia.Editor.Session.WorldNodes.GetTransform2D",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesGetTransform2D)),
        description: "Get a 2D world node transform.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("worldSpace", "bool", false, "Compose the 2D parent chain when true; local by default."),
        ],
        result: "object NodePose2D { position: vec2, rotation: f32, scale: vec2 }",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: ["Strictly 2D. A 3D node must use GetTransform3D. A general node has no transform of any kind and is a State error."],
    }
    EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM2D => WorldWorldNodesSetTransform2D {
        api: "Acacia.Editor.Session.WorldNodes.SetTransform2D",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesSetTransform2D)),
        description: "Set a 2D world node transform.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("transform", "object { position: vec2, rotation: f32, scale: vec2 }", true, "Structured transform. All fields are required."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: ["Strictly 2D. A 3D node must use SetTransform3D. A general node has no transform of any kind and is a State error that writes nothing."],
    }
    EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D => WorldWorldNodesGetTransform3D {
        api: "Acacia.Editor.Session.WorldNodes.GetTransform3D",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesGetTransform3D)),
        description: "Get a 3D world node transform.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("worldSpace", "bool", false, "Compose the 3D parent chain when true; local by default."),
        ],
        result: "object NodePose3D { position: vec3, rotation: quat, scale: vec3 }",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: ["Strictly 3D. A 2D node must use GetTransform2D. A general node has no transform of any kind and is a State error."],
    }
    EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM3D => WorldWorldNodesSetTransform3D {
        api: "Acacia.Editor.Session.WorldNodes.SetTransform3D",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesSetTransform3D)),
        description: "Set a 3D world node transform.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("transform", "object { position: vec3, rotation: quat, scale: vec3 }", true, "Structured transform. All fields are required."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: ["Strictly 3D. A 2D node must use SetTransform2D. A general node has no transform of any kind and is a State error that writes nothing."],
    }
    EDITOR_SESSION_WORLD_NODES_FIND_BY_NAME => WorldWorldNodesFindByName {
        api: "Acacia.Editor.Session.WorldNodes.FindByName",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldNodesFindByName)),
        description: "Find the first world node with a name.",
        arguments: [
            ("name", "string", true, "Node name."),
        ],
        result: "string NodeId | null",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_NODE_ASSETS_INSTANTIATE => WorldNodeAssetsInstantiate {
        api: "Acacia.Editor.Session.NodeAssets.Instantiate",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldNodeAssetsInstantiate)),
        description: "Instantiate a node asset as a new world node.",
        arguments: [
            ("nodeAssetPath", "string", true, "Node asset source path."),
            ("parent", "string NodeId", false, "Omit (or pass null) to create at the top level of the open node file; pass a node id to create under it. Placement is deterministic and never depends on the current selection."),
        ],
        result: "string NodeId",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_NODE_ASSETS_CREATE_NODE_ASSET => WorldNodeAssetsCreateNodeAsset {
        api: "Acacia.Editor.Session.NodeAssets.CreateNodeAsset",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldNodeAssetsCreateNodeAsset)),
        description: "Save the subtree rooted at a node as a reusable node asset under assets/node-assets/.",
        arguments: [
            ("node", "string NodeId", true, "The node whose subtree becomes the node asset root."),
            ("name", "string", true, "Node asset name (a single path segment, no extension)."),
        ],
        result: "command result; value is the new node asset's project-relative path",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: ["Errors if the node is unknown, the name is invalid, or assets/node-assets/<name>.acacia already exists."],
    }
    EDITOR_SESSION_WORLD_INSPECTOR_SET_COMPONENT_FIELD => WorldWorldInspectorSetComponentField {
        api: "Acacia.Editor.Session.WorldInspector.SetComponentField",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldInspectorSetComponentField)),
        description: "Set a raw component field string on a world node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("component", "string", true, "Component type."),
            ("field", "string", true, "Field name."),
            ("value", "string", true, "Serialized field value."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    EDITOR_SESSION_WORLD_INSPECTOR_SET_SCRIPT_FIELD => WorldWorldInspectorSetScriptField {
        api: "Acacia.Editor.Session.WorldInspector.SetScriptField",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::World(WorldRoute::WorldWorldInspectorSetScriptField)),
        description: "Set a raw script field string on a world node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("scriptName", "string", true, "Script name."),
            ("field", "string", true, "Field name."),
            ("value", "string", true, "Serialized field value."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
}

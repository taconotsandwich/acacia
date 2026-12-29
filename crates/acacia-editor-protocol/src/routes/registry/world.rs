route_group! {
    pub enum WorldRoute in World;
    pub static ROUTES;
    EDITOR_SESSION_SELECTION_NODES => WorldSelectionNodes {
        api: "Acacia.Editor.Session.Selection.Nodes",
        kind: Query,
        scope: Session,
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
        description: "Get one world node by id.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
        ],
        result: "object WorldNodeInfo",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_CAPTURE => WorldWorldNodesCapture {
        api: "Acacia.Editor.Session.WorldNodes.Capture",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Capture a world node with its subtree as authored, for Undo.Record to put back.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
        ],
        result: "object NodeSnapshot",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: [
            "Changes nothing and adds no undo step.",
            "It is no query: a query is answered from the published snapshot, which holds a node an instance \
             expands only as expanded, and the authored instance path and overrides are in the session.",
            "For a node an instance expands, the capture is of the root of that instance.",
            "The result is opaque: pass it back unchanged as previousSnapshot of a DeleteNode, ReparentNode or \
             RemoveComponent operation.",
        ],
    }
    EDITOR_SESSION_WORLD_NODES_RENAME => WorldWorldNodesRename {
        api: "Acacia.Editor.Session.WorldNodes.Rename",
        kind: Command,
        scope: Session,
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
        description: "Delete a world node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("options", "object { keepChildren: bool }", false, "With keepChildren, delete the node alone: its \
                children take its place under its parent, in their order, keeping their world transforms. Defaults \
                to deleting the subtree."),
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
        agent: true,
        description: "Move a world node under a new parent or to root.",
        arguments: [
            ("node", "string NodeId", true, "Child node id."),
            ("newParent", "string NodeId | omitted", false, "New parent node id. Omit to move to root."),
            ("options", "object { mode: \"KeepWorldTransform\" | \"KeepLocalTransform\", siblingIndex?: int }",
                false, "Which transform the node keeps, and its index among the new parent's children; past the \
                last child, or omitted, puts it last. Defaults to keeping the local transform."),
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
        description: "Find the first world node with a name.",
        arguments: [
            ("name", "string", true, "Node name."),
        ],
        result: "string NodeId | null",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_WORLD_NODES_FIND_ALL_BY_NAME => WorldWorldNodesFindAllByName {
        api: "Acacia.Editor.Session.WorldNodes.FindAllByName",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Find all world nodes with a name, in hierarchy order.",
        arguments: [
            ("name", "string", true, "Node name."),
        ],
        result: "list<string NodeId>",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_NODE_ASSETS_INSTANTIATE => WorldNodeAssetsInstantiate {
        api: "Acacia.Editor.Session.NodeAssets.Instantiate",
        kind: CommandValue,
        scope: Session,
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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

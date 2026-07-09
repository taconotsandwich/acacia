use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.World.Selection.Nodes" => route_descriptor(
            route,
            "query",
            "Return selected world nodes.",
            Vec::new(),
            "list<string NodeId>",
            Vec::new(),
        ),

        "Acacia.Editor.World.Selection.Active" => route_descriptor(
            route,
            "query",
            "Return the active selected world node.",
            Vec::new(),
            "string NodeId | null",
            Vec::new(),
        ),

        "Acacia.Editor.World.Selection.Set" => route_descriptor(
            route,
            "command",
            "Set world-node selection.",
            vec![
                route_arg("node", "string NodeId", false, "Node to select."),
                route_arg(
                    "nodes",
                    "list<string NodeId>",
                    false,
                    "Node list; first item becomes active.",
                ),
            ],
            "command result",
            vec!["Either node or nodes is required. Empty input is treated as success/no-op."],
        ),

        "Acacia.Editor.World.Selection.Clear" => route_descriptor(
            route,
            "command",
            "Clear world-node selection.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.GetRootNodes" => route_descriptor(
            route,
            "query",
            "List root world nodes.",
            Vec::new(),
            "list<WorldNodeInfo>",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.GetChildren" => route_descriptor(
            route,
            "query",
            "List direct children for a world node.",
            vec![route_arg("node", "string NodeId", true, "Parent node id.")],
            "list<WorldNodeInfo>",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.GetNode" => route_descriptor(
            route,
            "query",
            "Get one world node by id.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "object WorldNodeInfo",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.Rename" => route_descriptor(
            route,
            "command",
            "Rename a world node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("name", "string", true, "New node name."),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.CreateNode" => route_descriptor(
            route,
            "command+value",
            "Create a world node.",
            vec![route_arg(
                "options",
                "object { name?: string, parent?: string NodeId, transform?: EditorTransform, \
                 dimension: \"general\" | \"2d\" | \"3d\" }",
                true,
                "Structured create options. Omit 'parent' (or pass null) to create at the top \
                 level of the open node file; pass a node id to create under it (placement is \
                 deterministic and never depends on the current selection). 'dimension' is \
                 required and pins the new node's kind. \
                 A general node has no transform, so combining dimension='general' with a \
                 transform is an error.",
            )],
            "string NodeId | null",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.Duplicate" => route_descriptor(
            route,
            "command+value",
            "Duplicate a world node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "string NodeId | null",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.Delete" => route_descriptor(
            route,
            "command",
            "Delete a world node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.Reparent" => route_descriptor(
            route,
            "command",
            "Move a world node under a new parent or to root.",
            vec![
                route_arg("node", "string NodeId", true, "Child node id."),
                route_arg("newParent", "string NodeId | omitted", false, "New parent node id. Omit to move to root."),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.Reorder" => route_descriptor(
            route,
            "command",
            "Set a world node sibling index.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("siblingIndex", "i32", true, "New sibling index."),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.SetEnabled" => route_descriptor(
            route,
            "command",
            "Set world node enabled state.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("enabled", "bool", true, "New enabled state."),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldNodes.GetTransform2D" => route_descriptor(
            route,
            "query",
            "Get a 2D world node transform.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "object EditorTransform2D { position: vec2, rotation: f32, scale: vec2 }",
            vec![
                "Strictly 2D. A 3D node must use GetTransform3D. A general node has no transform \
                 of any kind and is a State error.",
            ],
        ),

        "Acacia.Editor.World.WorldNodes.SetTransform2D" => route_descriptor(
            route,
            "command",
            "Set a 2D world node transform.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "transform",
                    "object { position: vec2, rotation: f32, scale: vec2 }",
                    true,
                    "Structured transform. All fields are required.",
                ),
            ],
            "command result",
            vec![
                "Strictly 2D. A 3D node must use SetTransform3D. A general node has no transform \
                 of any kind and is a State error that writes nothing.",
            ],
        ),

        "Acacia.Editor.World.WorldNodes.GetTransform3D" => route_descriptor(
            route,
            "query",
            "Get a 3D world node transform.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "object EditorTransform { position: vec3, rotation: quat, scale: vec3 }",
            vec![
                "Strictly 3D. A 2D node must use GetTransform2D. A general node has no transform \
                 of any kind and is a State error.",
            ],
        ),

        "Acacia.Editor.World.WorldNodes.SetTransform3D" => route_descriptor(
            route,
            "command",
            "Set a 3D world node transform.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "transform",
                    "object { position: vec3, rotation: quat, scale: vec3 }",
                    true,
                    "Structured transform. All fields are required.",
                ),
            ],
            "command result",
            vec![
                "Strictly 3D. A 2D node must use SetTransform2D. A general node has no transform \
                 of any kind and is a State error that writes nothing.",
            ],
        ),

        "Acacia.Editor.World.WorldNodes.FindByName" => route_descriptor(
            route,
            "query",
            "Find the first world node with a name.",
            vec![route_arg("name", "string", true, "Node name.")],
            "string NodeId | null",
            Vec::new(),
        ),

        "Acacia.Editor.World.NodeAssets.Instantiate" => route_descriptor(
            route,
            "command",
            "Instantiate a node asset as a new world node.",
            vec![
                route_arg("nodeAssetPath", "string", true, "Node asset source path."),
                route_arg(
                    "parent",
                    "string NodeId",
                    false,
                    "Omit (or pass null) to create at the top level of the open node file; pass a \
                     node id to create under it. Placement is deterministic and never depends on \
                     the current selection.",
                ),
            ],
            "string NodeId",
            Vec::new(),
        ),

        "Acacia.Editor.World.NodeAssets.CreateNodeAsset" => route_descriptor(
            route,
            "command",
            "Save the subtree rooted at a node as a reusable node asset under assets/node-assets/.",
            vec![
                route_arg("node", "string NodeId", true, "The node whose subtree becomes the node asset root."),
                route_arg("name", "string", true, "Node asset name (a single path segment, no extension)."),
            ],
            "command result; value is the new node asset's project-relative path",
            vec!["Errors if the node is unknown, the name is invalid, or assets/node-assets/<name>.acacia already exists."],
        ),

        "Acacia.Editor.World.WorldInspector.SetScriptField" => route_descriptor(
            route,
            "command",
            "Set a raw script field string on a world node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("scriptName", "string", true, "Script name."),
                route_arg("field", "string", true, "Field name."),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
}

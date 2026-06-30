use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.Inspection.Inspector.Inspect" => route_descriptor(
            route,
            "query",
            "Return inspector context for one or more world nodes.",
            vec![
                route_arg("node", "string NodeId", false, "Single target node."),
                route_arg("nodes", "list<string NodeId>", false, "Multiple target nodes."),
            ],
            // The `scripts` entry carries each attached script's descriptor-driven
            // field model (`manifestKnown` plus a `properties` list of
            // {schema, value}) alongside the raw `fields` table, so an agent reads
            // back the same typed fields the inspector renders.
            "object InspectorContext",
            vec!["Either node or nodes is required."],
        ),

        "Acacia.Editor.Inspection.Inspector.GetComponentSchemas" => route_descriptor(
            route,
            "query",
            "List schemas for components attached to one node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "list<ComponentSchema>",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.GetAttachableComponents" => route_descriptor(
            route,
            "query",
            "List authoring components that may be attached to one node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "list<ComponentSchema>",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.AttachComponent" => route_descriptor(
            route,
            "command",
            "Attach a component to one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.RemoveComponent" => route_descriptor(
            route,
            "command",
            "Remove a component from one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.GetAttachableScripts" => route_descriptor(
            route,
            "query",
            "List compiled C# script types that may be attached to one node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "list<string>",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.AttachScript" => route_descriptor(
            route,
            "command",
            "Attach a compiled C# script (AcaciaScript subclass) to one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "script",
                    "string",
                    true,
                    "Compiled script full name or unambiguous short name; resolved against behavior_manifest.json.",
                ),
            ],
            "command result",
            vec!["The runtime instantiates and ticks the script on play; the script must be compiled (BuildScripts) to run."],
        ),

        "Acacia.Editor.Inspection.Inspector.DetachScript" => route_descriptor(
            route,
            "command",
            "Detach a C# script from one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "script",
                    "string",
                    true,
                    "Attached script key or a fully-qualified name whose short form matches.",
                ),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.SetScriptEnabled" => route_descriptor(
            route,
            "command",
            "Enable or disable an attached C# script on one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "script",
                    "string",
                    true,
                    "Attached script key or a fully-qualified name whose short form matches.",
                ),
                route_arg(
                    "enabled",
                    "bool",
                    true,
                    "Whether the script should instantiate during play.",
                ),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.GetValue" => route_descriptor(
            route,
            "query",
            "Read a typed inspector property value.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg(
                    "path",
                    "string | object { value: string }",
                    true,
                    "Property path.",
                ),
            ],
            "object PropertyValue",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.SetValue" => route_descriptor(
            route,
            "command",
            "Write a typed inspector property value.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg(
                    "path",
                    "string | object { value: string }",
                    true,
                    "Property path.",
                ),
                route_arg(
                    "value",
                    "string | bool | number | object PropertyValue",
                    true,
                    "New property value.",
                ),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.ArrayEdit" => route_descriptor(
            route,
            "command",
            "Insert, remove, or reorder an element of an array field on a node's component. The path addresses the array (e.g. `waypoints` or `groups[0].items`); inserts append a default-valued element typed from the array's element type.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg("path", "string", true, "Path to the array field."),
                route_arg("op", "string", true, "One of 'insert', 'remove', 'move'."),
                route_arg("index", "u64", false, "Element index for 'remove'."),
                route_arg("from", "u64", false, "Source index for 'move'."),
                route_arg("to", "u64", false, "Destination index for 'move'."),
            ],
            "command result",
            vec!["Errors when the path does not point to an array, an index is out of bounds, or the node is a node instance."],
        ),

        "Acacia.Editor.Inspection.Inspector.ResetComponent" => route_descriptor(
            route,
            "command",
            "Reset one component to descriptor defaults.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.RevertProperty" => route_descriptor(
            route,
            "command",
            "Revert one overridden node instance property to the node-asset baseline.",
            vec![
                route_arg("node", "string NodeId", true, "Node id (instance root or descendant)."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg("path", "string", true, "Field name."),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.Inspector.RevertAll" => route_descriptor(
            route,
            "command",
            "Revert all overrides on the node instance owning the node.",
            vec![route_arg(
                "node",
                "string NodeId",
                true,
                "Node id (instance root or descendant).",
            )],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.InspectorEditorRegistry.Register" => route_descriptor(
            route,
            "command",
            "Register an inspector editor descriptor.",
            vec![route_arg(
                "descriptor",
                "object { id: string, componentType: string|object, displayName?: string, priority?: i64 }",
                true,
                "Inspector editor descriptor.",
            )],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Inspection.InspectorEditorRegistry.GetRegisteredEditors" => {
            route_descriptor(
                route,
                "query",
                "List registered inspector editor descriptors.",
                Vec::new(),
                "list<InspectorEditorDescriptor>",
                Vec::new(),
            )
        }
        "Acacia.Editor.World.WorldInspector.SetComponentField" => route_descriptor(
            route,
            "command",
            "Set a raw component field string on a world node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("componentType", "string", true, "Component type."),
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

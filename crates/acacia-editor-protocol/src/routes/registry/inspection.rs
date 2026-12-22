route_group! {
    pub enum InspectionRoute;
    pub static ROUTES;
    INSPECTION_INSPECTOR_INSPECT => InspectionInspectorInspect {
        api: "Acacia.Editor.Inspection.Inspector.Inspect",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorInspect)),
        description: "Return inspector context for one or more world nodes.",
        arguments: [
            ("node", "string NodeId", false, "Single target node."),
            ("nodes", "list<string NodeId>", false, "Multiple target nodes."),
        ],
        result: "object InspectorContext",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: ["Exactly one of node or nodes is required, and every supplied node id must be a non-empty string."],
    }
    INSPECTION_INSPECTOR_GET_COMPONENT_SCHEMAS => InspectionInspectorGetComponentSchemas {
        api: "Acacia.Editor.Inspection.Inspector.GetComponentSchemas",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorGetComponentSchemas)),
        description: "List schemas for components attached to one node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
        ],
        result: "list<ComponentSchema>",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: [],
    }
    INSPECTION_INSPECTOR_GET_ATTACHABLE_COMPONENTS => InspectionInspectorGetAttachableComponents {
        api: "Acacia.Editor.Inspection.Inspector.GetAttachableComponents",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorGetAttachableComponents)),
        description: "List authoring components that may be attached to one node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
        ],
        result: "list<ComponentSchema>",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: [],
    }
    INSPECTION_INSPECTOR_ATTACH_COMPONENT => InspectionInspectorAttachComponent {
        api: "Acacia.Editor.Inspection.Inspector.AttachComponent",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorAttachComponent)),
        description: "Attach a component to one node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("componentType", "string | object { stableId?: string, displayName?: string }", true, "Component descriptor key/name/id/display name."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld, crate::routes::RouteRequirement::ComponentManifest],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: [],
    }
    INSPECTION_INSPECTOR_REMOVE_COMPONENT => InspectionInspectorRemoveComponent {
        api: "Acacia.Editor.Inspection.Inspector.RemoveComponent",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorRemoveComponent)),
        description: "Remove a component from one node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("componentType", "string | object { stableId?: string, displayName?: string }", true, "Component descriptor key/name/id/display name."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld, crate::routes::RouteRequirement::ComponentManifest],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: [],
    }
    INSPECTION_INSPECTOR_GET_ATTACHABLE_SCRIPTS => InspectionInspectorGetAttachableScripts {
        api: "Acacia.Editor.Inspection.Inspector.GetAttachableScripts",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorGetAttachableScripts)),
        description: "List compiled C# script types that may be attached to one node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
        ],
        result: "list<string>",
        requirements: [crate::routes::RouteRequirement::ActiveWorld, crate::routes::RouteRequirement::CompiledScripts],
        refresh: [],
        notes: [],
    }
    INSPECTION_INSPECTOR_ATTACH_SCRIPT => InspectionInspectorAttachScript {
        api: "Acacia.Editor.Inspection.Inspector.AttachScript",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorAttachScript)),
        description: "Attach a compiled C# script (AcaciaScript subclass) to one node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("script", "string", true, "Compiled script full name or unambiguous short name; resolved against behavior_manifest.json."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld, crate::routes::RouteRequirement::CompiledScripts],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: ["The runtime instantiates and ticks the script on play; the script must be compiled (BuildScripts) to run."],
    }
    INSPECTION_INSPECTOR_DETACH_SCRIPT => InspectionInspectorDetachScript {
        api: "Acacia.Editor.Inspection.Inspector.DetachScript",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorDetachScript)),
        description: "Detach a C# script from one node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("script", "string", true, "Attached script key or a fully-qualified name whose short form matches."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: [],
    }
    INSPECTION_INSPECTOR_SET_SECTION_ENABLED => InspectionInspectorSetSectionEnabled {
        api: "Acacia.Editor.Inspection.Inspector.SetSectionEnabled",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorSetSectionEnabled)),
        description: "Enable or disable a component, transform, or script section on one node.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("section", "string", true, "Inspector section fold key."),
            ("enabled", "bool", true, "Whether the component participates in active queries."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: [],
    }
    INSPECTION_INSPECTOR_GET_VALUE => InspectionInspectorGetValue {
        api: "Acacia.Editor.Inspection.Inspector.GetValue",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorGetValue)),
        description: "Read a typed inspector property value.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("componentType", "string | object { stableId?: string, displayName?: string }", true, "Component descriptor key/name/id/display name."),
            ("path", "string | object { value: string }", true, "Property path."),
        ],
        result: "object PropertyValue",
        requirements: [crate::routes::RouteRequirement::ActiveWorld, crate::routes::RouteRequirement::ComponentManifest],
        refresh: [],
        notes: [],
    }
    INSPECTION_INSPECTOR_SET_VALUE => InspectionInspectorSetValue {
        api: "Acacia.Editor.Inspection.Inspector.SetValue",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorSetValue)),
        description: "Write a typed inspector property value on one or more world nodes.",
        arguments: [
            ("node", "string NodeId", false, "Single target node."),
            ("nodes", "list<string NodeId>", false, "Multiple target nodes."),
            ("componentType", "string | object { stableId?: string, displayName?: string }", true, "Component descriptor key/name/id/display name."),
            ("path", "string | object { value: string }", true, "Property path."),
            ("value", "string | bool | number | object PropertyValue", true, "New property value."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld, crate::routes::RouteRequirement::ComponentManifest],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: ["Exactly one of node or nodes is required, and every supplied node id must be a non-empty string."],
    }
    INSPECTION_INSPECTOR_ARRAY_EDIT => InspectionInspectorArrayEdit {
        api: "Acacia.Editor.Inspection.Inspector.ArrayEdit",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorArrayEdit)),
        description: "Insert, remove, or reorder an element of an array field on a node's component. The path addresses the array (e.g. `waypoints` or `groups[0].items`); inserts append a default-valued element typed from the array's element type.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("componentType", "string | object", true, "Component descriptor key/name/id/display name."),
            ("path", "string", true, "Path to the array field."),
            ("op", "string", true, "One of 'insert', 'remove', 'move'."),
            ("index", "u64", false, "Element index for 'remove'."),
            ("from", "u64", false, "Source index for 'move'."),
            ("to", "u64", false, "Destination index for 'move'."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld, crate::routes::RouteRequirement::ComponentManifest],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: ["Errors when the path does not point to an array, an index is out of bounds, or the node is a node instance."],
    }
    INSPECTION_INSPECTOR_RESET_COMPONENT => InspectionInspectorResetComponent {
        api: "Acacia.Editor.Inspection.Inspector.ResetComponent",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorResetComponent)),
        description: "Reset one component to descriptor defaults.",
        arguments: [
            ("node", "string NodeId", true, "Node id."),
            ("componentType", "string | object { stableId?: string, displayName?: string }", true, "Component descriptor key/name/id/display name."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld, crate::routes::RouteRequirement::ComponentManifest],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: [],
    }
    INSPECTION_INSPECTOR_REVERT_PROPERTY => InspectionInspectorRevertProperty {
        api: "Acacia.Editor.Inspection.Inspector.RevertProperty",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorRevertProperty)),
        description: "Revert one overridden node instance property to the node-asset baseline.",
        arguments: [
            ("node", "string NodeId", true, "Node id (instance root or descendant)."),
            ("componentType", "string | object { stableId?: string, displayName?: string }", true, "Component descriptor key/name/id/display name."),
            ("path", "string", true, "Field name."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld, crate::routes::RouteRequirement::ComponentManifest],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: [],
    }
    INSPECTION_INSPECTOR_REVERT_ALL => InspectionInspectorRevertAll {
        api: "Acacia.Editor.Inspection.Inspector.RevertAll",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::InspectionInspectorRevertAll)),
        description: "Revert all overrides on the node instance owning the node.",
        arguments: [
            ("node", "string NodeId", true, "Node id (instance root or descendant)."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::World],
        notes: [],
    }
    SETTINGS_SETTINGS_PAGE_VALUE => SettingsSettingsPageValue {
        api: "Acacia.Editor.Settings.SettingsPage.Value",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::SettingsSettingsPageValue)),
        description: "Read one project-settings field as its Inspector row shows it, or set it as editing that row does and read it back.",
        arguments: [
            ("field", "string", true, "Qualified settings field key, <category>/<field>."),
            ("value", "string", false, "New value; omitted, the field is only read."),
        ],
        result: "string",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::History],
        notes: ["A set is validated against the category's schema, saved to the category's settings file and undoable."],
    }
    SETTINGS_SETTINGS_PAGE_GET_REVISION => SettingsSettingsPageGetRevision {
        api: "Acacia.Editor.Settings.SettingsPage.GetRevision",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::SettingsSettingsPageGetRevision)),
        description: "The revision of a settings category's file: the SHA-256 of its bytes, empty while the file does not exist.",
        arguments: [
            ("category", "string", true, "Settings category key."),
        ],
        result: "string sha256",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: ["Pass it to EditFields so the edits are refused once the file changed."],
    }
    SETTINGS_SETTINGS_PAGE_EDIT_FIELDS => SettingsSettingsPageEditFields {
        api: "Acacia.Editor.Settings.SettingsPage.EditFields",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Inspection(InspectionRoute::SettingsSettingsPageEditFields)),
        description: "Apply edits to the fields of a settings category as one undo step: set values and add, remove or move list elements, addressed by paths such as buses[2].volume_db.",
        arguments: [
            ("category", "string", true, "Settings category key."),
            ("revision", "string sha256", false, "The revision the edits were made against, from GetRevision."),
            ("undoLabel", "string", true, "Label of the undo step."),
            ("edits", "list<object { path: string, value?: string, op?: \"add\" | \"remove\" | \"move\", index?: number, to?: number }>", true, "The edits, in order: a value sets the field at the path from its Inspector text; an op edits the list at the path, removing or moving the element at index (to its new index)."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Inspector, crate::routes::RefreshTarget::History],
        notes: ["Every edit is checked against the category's schema before any is applied. Errors when the file no longer holds the given revision. A registered tag or collision preset field rewrites other state, so it is refused here and set through Value. Journaled for undo/redo."],
    }
}

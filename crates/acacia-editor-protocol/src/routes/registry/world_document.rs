route_group! {
    pub enum WorldDocumentRoute;
    pub static ROUTES;
    WORLD_WORLD_DOCUMENT_CURRENT => WorldWorldDocumentCurrent {
        api: "Acacia.Editor.World.WorldDocument.Current",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentCurrent)),
        description: "Return the active world document, or null when no world document is loaded.",
        arguments: [
        ],
        result: "object WorldDocument { id, path, name } | null",
        requirements: [],
        refresh: [],
        notes: [],
    }
    WORLD_WORLD_DOCUMENT_NEW => WorldWorldDocumentNew {
        api: "Acacia.Editor.World.WorldDocument.New",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentNew)),
        description: "Create a new empty world document as the active document. Held in memory until saved.",
        arguments: [
            ("path", "string", false, "Project-relative path for the new world document."),
        ],
        result: "object WorldDocument { id, path, name }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::World],
        notes: [],
    }
    WORLD_WORLD_DOCUMENT_OPEN => WorldWorldDocumentOpen {
        api: "Acacia.Editor.World.WorldDocument.Open",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentOpen)),
        description: "Open a project-relative world document as the active document.",
        arguments: [
            ("path", "string", true, "Project-relative path to the .acacia world file to load."),
        ],
        result: "object WorldDocument { id, path, name }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::World],
        notes: ["Errors if no project is open, or the path escapes the project or does not exist."],
    }
    WORLD_WORLD_DOCUMENT_SAVE => WorldWorldDocumentSave {
        api: "Acacia.Editor.World.WorldDocument.Save",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentSave)),
        description: "Save the addressed active world document.",
        arguments: [
            ("id", "string", true, "World document id. Must match the active document path."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World],
        notes: ["Errors when no world document is loaded or the id is not the active document."],
    }
    WORLD_WORLD_DOCUMENT_SAVE_AS => WorldWorldDocumentSaveAs {
        api: "Acacia.Editor.World.WorldDocument.SaveAs",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentSaveAs)),
        description: "Repoint the addressed active world document at a new project-relative path and save it there.",
        arguments: [
            ("id", "string", true, "World document id. Must match the active document path."),
            ("path", "string", true, "Project-relative destination path for the world document."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World],
        notes: ["Errors when no world document is loaded, the id is not active, or the path escapes the project."],
    }
    WORLD_WORLD_DOCUMENT_CLOSE => WorldWorldDocumentClose {
        api: "Acacia.Editor.World.WorldDocument.Close",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentClose)),
        description: "Close the addressed active world document and clear the loaded world.",
        arguments: [
            ("id", "string", true, "World document id. Must match the active document path."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World],
        notes: ["Errors when no world document is loaded or the id is not the active document."],
    }
    WORLD_WORLD_DOCUMENT_PATH => WorldWorldDocumentPath {
        api: "Acacia.Editor.World.WorldDocument.Path",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentPath)),
        description: "Return the project-relative path for the addressed active world document.",
        arguments: [
            ("id", "string", true, "World document id. Must match the active document path."),
        ],
        result: "string",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: ["Errors when no world document is loaded or the id is not the active document."],
    }
    WORLD_WORLD_DOCUMENT_NAME => WorldWorldDocumentName {
        api: "Acacia.Editor.World.WorldDocument.Name",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentName)),
        description: "Return the display name for the addressed active world document.",
        arguments: [
            ("id", "string", true, "World document id. Must match the active document path."),
        ],
        result: "string",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: ["Errors when no world document is loaded or the id is not the active document."],
    }
    WORLD_WORLD_DOCUMENT_IS_DIRTY => WorldWorldDocumentIsDirty {
        api: "Acacia.Editor.World.WorldDocument.IsDirty",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentIsDirty)),
        description: "Return whether the addressed active world document has unsaved authored-node changes.",
        arguments: [
            ("id", "string", true, "World document id. Must match the active document path."),
        ],
        result: "bool",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: ["Errors when no world document is loaded or the id is not the active document."],
    }
    WORLD_WORLD_DOCUMENT_ROOTS => WorldWorldDocumentRoots {
        api: "Acacia.Editor.World.WorldDocument.Roots",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::WorldDocument(WorldDocumentRoute::WorldWorldDocumentRoots)),
        description: "Return root node ids for the addressed active world document.",
        arguments: [
            ("id", "string", true, "World document id. Must match the active document path."),
        ],
        result: "list<string>",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: ["Errors when no world document is loaded or the id is not the active document."],
    }
}

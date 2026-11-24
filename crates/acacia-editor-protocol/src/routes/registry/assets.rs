route_group! {
    pub enum AssetsRoute;
    pub static ROUTES;
    ASSETS_EDITOR_ASSETS_IMPORT => AssetsEditorAssetsImport {
        api: "Acacia.Editor.Assets.EditorAssets.Import",
        kind: Job,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsImport)),
        description: "Import one project asset and refresh editor asset state.",
        arguments: [
            ("path", "string", true, "Project-relative asset path, with or without assets/ prefix."),
            ("force", "bool", false, "Force import even if cache is fresh."),
        ],
        result: "object { jobId: u64 | null, message: string, result?: { assetId: string } }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["A running editor or headless session imports on a background worker and answers at once with the job's id; follow it through Session.Jobs.List, where the finished job's result names the asset. An agentic run waits for that job before it finishes and reports that result. A bare session with no background services imports before it answers, with jobId null and the result in the reply."],
    }
    ASSETS_EDITOR_ASSETS_CREATE_PRIMITIVE_MESH => AssetsEditorAssetsCreatePrimitiveMesh {
        api: "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsCreatePrimitiveMesh)),
        description: "Generate a primitive mesh asset (no modeling tool needed) and import it as a loadable Mesh.",
        arguments: [
            ("shape", "string (cube | sphere | plane | capsule)", true, "Primitive shape to generate."),
            ("name", "string", true, "Asset file stem; the mesh is written to assets/meshes/<name>.mesh."),
        ],
        result: "string AssetId",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-rendering3d")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Set MeshFilter3D.Mesh on a node to the returned id to render the primitive."],
    }
    ASSETS_EDITOR_ASSETS_CREATE_MATERIAL => AssetsEditorAssetsCreateMaterial {
        api: "Acacia.Editor.Assets.EditorAssets.CreateMaterial",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsCreateMaterial)),
        description: "Create an unlit material asset and import it as a loadable Material.",
        arguments: [
            ("name", "string", true, "Asset file stem; written to assets/materials/<name>.acaciadata."),
            ("baseColor", "list<number>[4] (RGBA)", false, "Base color; defaults to white [1,1,1,1]."),
        ],
        result: "string AssetId",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-rendering")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Set MeshRenderer3D.Material on a node to the returned id."],
    }
    ASSETS_EDITOR_ASSETS_CREATE_DATA_ASSET => AssetsEditorAssetsCreateDataAsset {
        api: "Acacia.Editor.Assets.EditorAssets.CreateDataAsset",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsCreateDataAsset)),
        description: "Create a data asset for a harvested AcaciaData type and import it. The file is a flat TOML document with the type header and one zero-valued line per schema field. Returns the new asset id.",
        arguments: [
            ("typeName", "string", true, "Harvested data type's short or fully qualified name; must exist in the built data manifest."),
            ("name", "string", true, "Asset file stem; written to assets/data/<name>.acaciadata."),
        ],
        result: "string AssetId",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::DataManifest],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors if no schema is built, the type is unknown, or assets/data/<name>.acaciadata exists."],
    }
    ASSETS_EDITOR_ASSETS_CREATE_UI_DOCUMENT => AssetsEditorAssetsCreateUIDocument {
        api: "Acacia.Editor.Assets.EditorAssets.CreateUIDocument",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsCreateUIDocument)),
        description: "Create a UI document asset at assets/ui/<name>.html from a default template, and register it. Returns the project-relative path.",
        arguments: [
            ("name", "string", true, "Asset file stem; written to assets/ui/<name>.html."),
        ],
        result: "string path",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors if the name is invalid or assets/ui/<name>.html already exists."],
    }
    ASSETS_EDITOR_ASSETS_CREATE_ANIMATION_CLIP => AssetsEditorAssetsCreateAnimationClip {
        api: "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsCreateAnimationClip)),
        description: "Create an empty animation-clip asset for the Timeline window at assets/animations/<name>.acaciadata and register it. The clip starts with no skeleton and no tracks. Returns the project-relative path.",
        arguments: [
            ("name", "string", true, "Asset file stem; written to assets/animations/<name>.acaciadata."),
            ("duration", "f64", false, "Clip duration in seconds (default 1.0)."),
            ("sampleRate", "f64", false, "Sample rate in Hz (default 30.0)."),
        ],
        result: "string path",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-animation3d")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors if the name is invalid or assets/animations/<name>.acaciadata already exists."],
    }
    ASSETS_EDITOR_ASSETS_CREATE_TIMELINE => AssetsEditorAssetsCreateTimeline {
        api: "Acacia.Editor.Assets.EditorAssets.CreateTimeline",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsCreateTimeline)),
        description: "Create an empty timeline asset for the timeline editor at assets/timelines/<name>.acaciadata.",
        arguments: [
            ("name", "string", true, "Asset file stem; written to assets/timelines/<name>.acaciadata."),
            ("duration", "f64", false, "Timeline duration in seconds (default 5.0)."),
        ],
        result: "string path",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-timeline")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["The created file is a typed data asset (type = \"TimelineAsset\") with empty bindings, tracks, markers, and groups.", "The Timeline inspector exposes duration editing and read-only counts."],
    }
    ASSETS_ASSET_IMPORTER_REGISTRY_GET_IMPORTERS => AssetsAssetImporterRegistryGetImporters {
        api: "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsAssetImporterRegistryGetImporters)),
        description: "List the active native importer catalog with stable ids, algorithm versions, packages, normalized extensions, and import stages.",
        arguments: [
        ],
        result: "list<AssetImporterDescriptor>",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_REFRESH => AssetsEditorAssetsRefresh {
        api: "Acacia.Editor.Assets.EditorAssets.Refresh",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsRefresh)),
        description: "Refresh asset registry state from disk with explicit scan/import behavior.",
        arguments: [
            ("options", "object { mode: ScanOnly | ImportStale }", true, "ScanOnly updates registry and lifecycle state. ImportStale also reimports stale assets."),
        ],
        result: "object { assetCount: i64, staleCount: i64, importedCount: i64 }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["The route rejects missing options and unknown modes."],
    }
    ASSETS_EDITOR_ASSETS_GET_FOLDERS => AssetsEditorAssetsGetFolders {
        api: "Acacia.Editor.Assets.EditorAssets.GetFolders",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsGetFolders)),
        description: "List immediate child folders below an asset folder.",
        arguments: [
            ("path", "string", true, "Asset folder path. Empty string means asset root."),
        ],
        result: "list<AssetFolderInfo>",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_GET_ASSETS => AssetsEditorAssetsGetAssets {
        api: "Acacia.Editor.Assets.EditorAssets.GetAssets",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsGetAssets)),
        description: "List assets directly inside one asset folder.",
        arguments: [
            ("folder", "string", true, "Asset folder path. Empty string means asset root."),
        ],
        result: "list<AssetInfo>",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_GET_ASSET => AssetsEditorAssetsGetAsset {
        api: "Acacia.Editor.Assets.EditorAssets.GetAsset",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsGetAsset)),
        description: "Get one asset by id.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
        ],
        result: "object AssetInfo",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_GET_ASSET_AT_PATH => AssetsEditorAssetsGetAssetAtPath {
        api: "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsGetAssetAtPath)),
        description: "Get one asset by project-relative path.",
        arguments: [
            ("path", "string", true, "Asset path."),
        ],
        result: "object AssetInfo | null",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_GET_PATH => AssetsEditorAssetsGetPath {
        api: "Acacia.Editor.Assets.EditorAssets.GetPath",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsGetPath)),
        description: "Resolve an asset id to its project-relative path.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
        ],
        result: "string",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_SEARCH => AssetsEditorAssetsSearch {
        api: "Acacia.Editor.Assets.EditorAssets.Search",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsSearch)),
        description: "Search imported asset registry entries.",
        arguments: [
            ("query", "object { text?: string, folder?: string, typeName?: string, labels?: list<string> }", false, "Structured search query."),
        ],
        result: "object { totalCount: u64, assets: list<AssetInfo> }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_GET_PREVIEW => AssetsEditorAssetsGetPreview {
        api: "Acacia.Editor.Assets.EditorAssets.GetPreview",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsGetPreview)),
        description: "Return preview metadata for one asset.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
        ],
        result: "object AssetPreview",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: ["Image assets return source dimensions and a null texture until the managed texture bridge exists; non-image assets return zero dimensions and null texture."],
    }
    ASSETS_EDITOR_ASSETS_GET_DEPENDENCIES => AssetsEditorAssetsGetDependencies {
        api: "Acacia.Editor.Assets.EditorAssets.GetDependencies",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsGetDependencies)),
        description: "Return direct dependencies and reverse dependents for one asset.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
        ],
        result: "object AssetDependencyInfo",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_REIMPORT => AssetsEditorAssetsReimport {
        api: "Acacia.Editor.Assets.EditorAssets.Reimport",
        kind: Job,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsReimport)),
        description: "Reimport one registered asset by id.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
        ],
        result: "object { jobId: u64 | null, message: string, result?: { assetId: string } }",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Runs as Import does, always rerunning the importer."],
    }
    ASSETS_EDITOR_ASSETS_RENAME => AssetsEditorAssetsRename {
        api: "Acacia.Editor.Assets.EditorAssets.Rename",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsRename)),
        description: "Rename one registered asset file.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
            ("newName", "string", true, "New filename."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_MOVE => AssetsEditorAssetsMove {
        api: "Acacia.Editor.Assets.EditorAssets.Move",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsMove)),
        description: "Move one registered asset to another asset folder.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
            ("targetFolder", "string", true, "Destination asset folder."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_DELETE => AssetsEditorAssetsDelete {
        api: "Acacia.Editor.Assets.EditorAssets.Delete",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsDelete)),
        description: "Delete one registered asset.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_CREATE_FOLDER => AssetsEditorAssetsCreateFolder {
        api: "Acacia.Editor.Assets.EditorAssets.CreateFolder",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsCreateFolder)),
        description: "Create an asset folder.",
        arguments: [
            ("parent", "string", true, "Parent asset folder."),
            ("name", "string", true, "New folder name."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_DELETE_FOLDER => AssetsEditorAssetsDeleteFolder {
        api: "Acacia.Editor.Assets.EditorAssets.DeleteFolder",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsDeleteFolder)),
        description: "Delete an empty asset folder.",
        arguments: [
            ("path", "string", true, "Asset folder path."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_GET_LABELS => AssetsEditorAssetsGetLabels {
        api: "Acacia.Editor.Assets.EditorAssets.GetLabels",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsGetLabels)),
        description: "Get labels assigned to one asset.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
        ],
        result: "list<string>",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_SET_LABELS => AssetsEditorAssetsSetLabels {
        api: "Acacia.Editor.Assets.EditorAssets.SetLabels",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsSetLabels)),
        description: "Replace labels assigned to one asset.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
            ("labels", "list<string>", true, "Labels to assign."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_SET_FIELD => AssetsEditorAssetsSetField {
        api: "Acacia.Editor.Assets.EditorAssets.SetField",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsSetField)),
        description: "Edit one importer setting, timeline field, typed data field, or material field of an asset.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
            ("field", "string", true, "Field key (the inspector 'Material' row's field_key, equal to the TOML key)."),
            ("value", "string", true, "Serialized field value."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not an editable material, the field is unknown, or the value is invalid. Journaled for undo/redo and reimports the asset."],
    }
    ASSETS_EDITOR_ASSETS_READ_BYTES => AssetsEditorAssetsReadBytes {
        api: "Acacia.Editor.Assets.EditorAssets.ReadBytes",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsReadBytes)),
        description: "Read the whole source file an asset was imported from.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
        ],
        result: "string base64 bytes",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: ["Errors when the asset or its source file is missing."],
    }
    ASSETS_EDITOR_ASSETS_WRITE_BYTES => AssetsEditorAssetsWriteBytes {
        api: "Acacia.Editor.Assets.EditorAssets.WriteBytes",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsWriteBytes)),
        description: "Write the whole of a project file under assets/, creating it when missing, and import it as one undo step. Returns the asset id.",
        arguments: [
            ("path", "string", true, "Project-relative path under assets/."),
            ("bytes", "string base64 bytes", true, "The file's new contents."),
            ("undoLabel", "string", true, "Label of the undo step."),
        ],
        result: "string AssetId",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Journaled: undo restores the old bytes, or moves a file the write created into the editor trash. Writing the bytes an imported file already holds records no undo step. Errors when no importer accepts the file; the file is then left as it was."],
    }
    ASSETS_EDITOR_ASSETS_GET_SOURCE_REVISION => AssetsEditorAssetsGetSourceRevision {
        api: "Acacia.Editor.Assets.EditorAssets.GetSourceRevision",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsGetSourceRevision)),
        description: "The revision of the source file an asset was imported from: the SHA-256 of its bytes.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
        ],
        result: "string sha256",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [],
        notes: ["Pass it to EditFields so the edits are refused once the source changed."],
    }
    ASSETS_EDITOR_ASSETS_EDIT_FIELDS => AssetsEditorAssetsEditFields {
        api: "Acacia.Editor.Assets.EditorAssets.EditFields",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsEditFields)),
        description: "Apply edits to the fields of a typed data asset as one undo step: set values and add, remove or move array elements, addressed by paths such as waves[2].delay.",
        arguments: [
            ("id", "string AssetId", true, "Asset id."),
            ("revision", "string sha256", false, "The source revision the edits were made against, from GetSourceRevision."),
            ("undoLabel", "string", true, "Label of the undo step."),
            ("edits", "list<object { path: string, value?: string, op?: \"add\" | \"remove\" | \"move\", index?: number, to?: number }>", true, "The edits, in order: a value sets the field at the path from its Inspector text; an op edits the array at the path, removing or moving the element at index (to its new index)."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Every edit is checked against the data type's schema before any is applied. Errors when the asset's source no longer holds the given revision. An added element holds its type's defaults and goes at the end. Journaled for undo/redo and reimports the asset."],
    }
    ASSETS_NODE_ASSETS_SET_NODE_FIELD => AssetsNodeAssetsSetNodeField {
        api: "Acacia.Editor.Assets.NodeAssets.SetNodeField",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsNodeAssetsSetNodeField)),
        description: "Edit one local node field inside a Node asset source file.",
        arguments: [
            ("asset", "string AssetId", true, "Node asset id."),
            ("node", "string NodeId", true, "Local node id inside the asset."),
            ("field", "string", true, "Node field: name, active, or order."),
            ("value", "string", true, "Serialized field value."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a Node asset source, the node is missing, the field is unsupported, or the value is invalid. Journaled for undo/redo and reimports the asset."],
    }
    ASSETS_CSS_ASSETS_SET_STYLESHEET_FIELD => AssetsCssAssetsSetStylesheetField {
        api: "Acacia.Editor.Assets.CssAssets.SetStylesheetField",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsCssAssetsSetStylesheetField)),
        description: "Edit one selector or declaration value in a standalone CSS asset.",
        arguments: [
            ("asset", "string AssetId", true, "CSS asset id."),
            ("field", "string", true, "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>."),
            ("value", "string", true, "Serialized selector or declaration value."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a standalone .css asset, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the CSS asset."],
    }
    UI_UI_DOCUMENTS_SET_ELEMENT_FIELD => UIUIDocumentsSetElementField {
        api: "Acacia.Editor.UI.UIDocuments.SetElementField",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::UIUIDocumentsSetElementField)),
        description: "Edit one field of a UIDocument element identified by its required data-acacia-id.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
            ("element", "string", true, "Stable element id from the data-acacia-id attribute."),
            ("field", "string", true, "Element field: text, class, style, or attr:<name>."),
            ("value", "string", true, "Serialized field value."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the element is missing, the field is unsupported, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
    }
    UI_UI_DOCUMENTS_SET_STYLESHEET_FIELD => UIUIDocumentsSetStylesheetField {
        api: "Acacia.Editor.UI.UIDocuments.SetStylesheetField",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::UIUIDocumentsSetStylesheetField)),
        description: "Edit one selector or declaration value in a project-local CSS file linked from a UIDocument.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
            ("href", "string", true, "Stylesheet href exactly as authored in the UIDocument link tag."),
            ("field", "string", true, "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>."),
            ("value", "string", true, "Serialized selector or declaration value."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a UIDocument source, the href is not a project-local .css file, the stylesheet is missing, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the owning UIDocument asset."],
    }
    UI_UI_DOCUMENTS_SET_STYLE_PROPERTY => UIUIDocumentsSetStyleProperty {
        api: "Acacia.Editor.UI.UIDocuments.SetStyleProperty",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::UIUIDocumentsSetStyleProperty)),
        description: "Set one CSS property for a UIDocument element identified by its required data-acacia-id.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
            ("element", "string", true, "Stable element id from the data-acacia-id attribute."),
            ("property", "string", true, "CSS property name, for example width or background-color."),
            ("value", "string", true, "Serialized CSS value."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Resolves the element's active declaration and edits that source: inline style, embedded <style>, or linked project-local .css. If the property is missing, creates an explicit #id rule in the last editable stylesheet source. Errors when the element is missing, the property/value is invalid, or the element lacks an id needed for a new explicit rule. Journaled for undo/redo and reimports the owning UIDocument asset."],
    }
    UI_UI_DOCUMENTS_INSERT_ELEMENT_TEMPLATE => UIUIDocumentsInsertElementTemplate {
        api: "Acacia.Editor.UI.UIDocuments.InsertElementTemplate",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::UIUIDocumentsInsertElementTemplate)),
        description: "Insert one authored HTML/CSS UI element template into a UIDocument. The inserted element receives an explicit data-acacia-id and the matching CSS class/style block.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
            ("parent", "string", false, "Parent data-acacia-id. Empty or omitted inserts under <body>."),
            ("template", "string", true, "Template key: panel, label, button, image, or video."),
        ],
        result: "string inserted data-acacia-id",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the parent element is missing, the template key is unknown, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
    }
    UI_UI_DOCUMENTS_PREPARE_AUTHORING_IDS => UIUIDocumentsPrepareAuthoringIds {
        api: "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::UIUIDocumentsPrepareAuthoringIds)),
        description: "Explicitly rewrite an imported UIDocument source to add stable data-acacia-id attributes for strict hierarchy authoring.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::OpenProject, crate::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [crate::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a UIDocument source, existing data-acacia-id values are duplicated, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
    }
    ASSETS_EDITOR_ASSETS_START_ASSET_EDITING => AssetsEditorAssetsStartAssetEditing {
        api: "Acacia.Editor.Assets.EditorAssets.StartAssetEditing",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsStartAssetEditing)),
        description: "Record an asset-editing batch boundary.",
        arguments: [
        ],
        result: "no-op command result",
        requirements: [],
        refresh: [],
        notes: [],
    }
    ASSETS_EDITOR_ASSETS_STOP_ASSET_EDITING => AssetsEditorAssetsStopAssetEditing {
        api: "Acacia.Editor.Assets.EditorAssets.StopAssetEditing",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsEditorAssetsStopAssetEditing)),
        description: "Record an asset-editing batch boundary.",
        arguments: [
        ],
        result: "no-op command result",
        requirements: [],
        refresh: [],
        notes: [],
    }

    ASSETS_TILESET3D_GET_TILES => AssetsTileset3DGetTiles {
        api: "Acacia.Editor.Assets.Tileset3D.GetTiles",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Assets(AssetsRoute::AssetsTileset3DGetTiles)),
        description: "JSON tiles with validated mesh parts.",
        arguments: [("id", "string", true, "Imported tileset asset id.")],
        result: "string",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-tilemap3d")],
        refresh: [],
        notes: ["Uses the engine Tilemap3D implementation."],
    }
}

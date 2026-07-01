use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.Assets.EditorAssets.Import" => route_descriptor(
            route,
            "command+value",
            "Import one project asset and refresh editor asset state.",
            vec![
                route_arg(
                    "path",
                    "string",
                    true,
                    "Project-relative asset path, with or without assets/ prefix.",
                ),
                route_arg("force", "bool", false, "Force import even if cache is fresh."),
                route_arg(
                    "importerId",
                    "string",
                    false,
                    "Specific importer id from AssetImporterRegistry.GetImporters.",
                ),
            ],
            "string AssetId | null",
            vec!["Returns the imported asset id when import succeeds and the asset can be resolved by path."],
        ),

        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh" => route_descriptor(
            route,
            "command+value",
            "Generate a primitive mesh asset (no modeling tool needed) and import it as a loadable Mesh.",
            vec![
                route_arg(
                    "shape",
                    "string (cube | sphere | plane | capsule)",
                    true,
                    "Primitive shape to generate.",
                ),
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; the mesh is written to assets/meshes/<name>.mesh.",
                ),
            ],
            "string AssetId",
            vec!["Set MeshFilter3D.Mesh on a node to the returned id to render the primitive."],
        ),

        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Assets.EditorAssets.CreateMaterial" => route_descriptor(
            route,
            "command+value",
            "Create an unlit material asset and import it as a loadable Material.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/materials/<name>.acaciadata.",
                ),
                route_arg(
                    "baseColor",
                    "list<number>[4] (RGBA)",
                    false,
                    "Base color; defaults to white [1,1,1,1].",
                ),
            ],
            "string AssetId",
            vec!["Set MeshRenderer3D.Material on a node to the returned id."],
        ),

        "Acacia.Editor.Assets.EditorAssets.CreateDataAsset" => route_descriptor(
            route,
            "command+value",
            "Create a data asset for a harvested AcaciaData type and import it. The file is a flat TOML document with the type header and one zero-valued line per schema field. Returns the new asset id.",
            vec![
                route_arg(
                    "typeName",
                    "string",
                    true,
                    "Harvested data type's short or fully qualified name; must exist in the built data manifest.",
                ),
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/data/<name>.acaciadata.",
                ),
            ],
            "string AssetId",
            vec!["Errors if no schema is built, the type is unknown, or assets/data/<name>.acaciadata exists."],
        ),

        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.Assets.EditorAssets.CreateUIDocument" => route_descriptor(
            route,
            "command+value",
            "Create a UI document asset at assets/ui/<name>.html from a default template, and register it. Returns the project-relative path.",
            vec![route_arg(
                "name",
                "string",
                true,
                "Asset file stem; written to assets/ui/<name>.html.",
            )],
            "string path",
            vec!["Errors if the name is invalid or assets/ui/<name>.html already exists."],
        ),

        #[cfg(feature = "editor-package-acacia-animation")]
        "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip" => route_descriptor(
            route,
            "command+value",
            "Create an empty animation-clip asset for the Timeline window at assets/animations/<name>.acaciadata and register it. The clip starts with no skeleton and no tracks. Returns the project-relative path.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/animations/<name>.acaciadata.",
                ),
                route_arg("duration", "f64", false, "Clip duration in seconds (default 1.0)."),
                route_arg("sampleRate", "f64", false, "Sample rate in Hz (default 30.0)."),
            ],
            "string path",
            vec!["Errors if the name is invalid or assets/animations/<name>.acaciadata already exists."],
        ),

        #[cfg(feature = "editor-package-acacia-timeline")]
        "Acacia.Editor.Assets.EditorAssets.CreateTimeline" => route_descriptor(
            route,
            "command+value",
            "Create an empty timeline asset for the timeline editor at assets/timelines/<name>.acaciadata.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/timelines/<name>.acaciadata.",
                ),
                route_arg(
                    "duration",
                    "f64",
                    false,
                    "Timeline duration in seconds (default 5.0).",
                ),
            ],
            "string path",
            vec![
                "The created file is a typed data asset (type = \"Timeline\") with empty bindings, tracks, markers, and groups.",
                "The Timeline inspector exposes duration editing and read-only counts.",
            ],
        ),

        "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters" => route_descriptor(
            route,
            "query",
            "List built-in asset importers and supported extensions.",
            Vec::new(),
            "list<AssetImporterDescriptor>",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.ManagedAssetImporter.Commit" => route_descriptor(
            route,
            "command+value",
            "Register outputs produced by a managed importer.",
            vec![route_arg(
                "outputs",
                "list<object { asset: string AssetId, path: string, typeName: string }>",
                true,
                "Imported asset outputs to atomically register.",
            )],
            "string AssetId of first output",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.Refresh" => route_descriptor(
            route,
            "command+value",
            "Refresh asset registry state from disk with explicit scan/import behavior.",
            vec![route_arg(
                "options",
                "object { mode: ScanOnly | ImportStale }",
                true,
                "ScanOnly updates registry and lifecycle state. ImportStale also reimports stale assets.",
            )],
            "object { assetCount: i64, staleCount: i64, importedCount: i64 }",
            vec!["The route rejects missing options and unknown modes."],
        ),

        "Acacia.Editor.Assets.EditorAssets.GetFolders" => route_descriptor(
            route,
            "query",
            "List immediate child folders below an asset folder.",
            vec![route_arg(
                "path",
                "string",
                true,
                "Asset folder path. Empty string means asset root.",
            )],
            "list<AssetFolderInfo>",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.GetAssets" => route_descriptor(
            route,
            "query",
            "List assets directly inside one asset folder.",
            vec![route_arg(
                "folder",
                "string",
                true,
                "Asset folder path. Empty string means asset root.",
            )],
            "list<AssetInfo>",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.GetAsset" => route_descriptor(
            route,
            "query",
            "Get one asset by id.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "object AssetInfo",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath" => route_descriptor(
            route,
            "query",
            "Get one asset by project-relative path.",
            vec![route_arg("path", "string", true, "Asset path.")],
            "object AssetInfo | null",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.GetPath" => route_descriptor(
            route,
            "query",
            "Resolve an asset id to its project-relative path.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "string",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.Search" => route_descriptor(
            route,
            "query",
            "Search imported asset registry entries.",
            vec![route_arg(
                "query",
                "object { text?: string, folder?: string, typeName?: string, labels?: list<string> }",
                false,
                "Structured search query.",
            )],
            "object { totalCount: u64, assets: list<AssetInfo> }",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.GetPreview" => route_descriptor(
            route,
            "query",
            "Return preview metadata for one asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "object AssetPreview",
            vec!["Image assets return source dimensions and a null texture until the managed texture bridge exists; non-image assets return zero dimensions and null texture."],
        ),

        "Acacia.Editor.Assets.EditorAssets.GetDependencies" => route_descriptor(
            route,
            "query",
            "Return direct dependencies and reverse dependents for one asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "object AssetDependencyInfo",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.Reimport" => route_descriptor(
            route,
            "command+value",
            "Reimport one registered asset by id.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "string AssetId",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.Rename" => route_descriptor(
            route,
            "command",
            "Rename one registered asset file.",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg("newName", "string", true, "New filename."),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.Move" => route_descriptor(
            route,
            "command",
            "Move one registered asset to another asset folder.",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg("targetFolder", "string", true, "Destination asset folder."),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.Delete" => route_descriptor(
            route,
            "command",
            "Delete one registered asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.CreateFolder" => route_descriptor(
            route,
            "command",
            "Create an asset folder.",
            vec![
                route_arg("parent", "string", true, "Parent asset folder."),
                route_arg("name", "string", true, "New folder name."),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.DeleteFolder" => route_descriptor(
            route,
            "command",
            "Delete an empty asset folder.",
            vec![route_arg("path", "string", true, "Asset folder path.")],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.GetLabels" => route_descriptor(
            route,
            "query",
            "Get labels assigned to one asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "list<string>",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.SetLabels" => route_descriptor(
            route,
            "command",
            "Replace labels assigned to one asset.",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg("labels", "list<string>", true, "Labels to assign."),
            ],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Assets.EditorAssets.SetField" => route_descriptor(
            route,
            "command",
            "Edit one editable parameter of an asset (currently material sources).",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Field key (the inspector 'Material' row's field_key, equal to the TOML key).",
                ),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            vec!["Errors when the asset is not an editable material, the field is unknown, or the value is invalid. Journaled for undo/redo and reimports the asset."],
        ),

        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetElementField" => route_descriptor(
            route,
            "command",
            "Edit one field of a UIDocument element identified by its required data-acacia-id.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "element",
                    "string",
                    true,
                    "Stable element id from the data-acacia-id attribute.",
                ),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Element field: text, class, style, or attr:<name>.",
                ),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the element is missing, the field is unsupported, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),

        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetStylesheetField" => route_descriptor(
            route,
            "command",
            "Edit one selector or declaration value in a project-local CSS file linked from a UIDocument.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "href",
                    "string",
                    true,
                    "Stylesheet href exactly as authored in the UIDocument link tag.",
                ),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>.",
                ),
                route_arg("value", "string", true, "Serialized selector or declaration value."),
            ],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, the href is not a project-local .css file, the stylesheet is missing, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the owning UIDocument asset."],
        ),

        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.Assets.CssAssets.SetStylesheetField" => route_descriptor(
            route,
            "command",
            "Edit one selector or declaration value in a standalone CSS asset.",
            vec![
                route_arg("asset", "string AssetId", true, "CSS asset id."),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>.",
                ),
                route_arg("value", "string", true, "Serialized selector or declaration value."),
            ],
            "command result",
            vec!["Errors when the asset is not a standalone .css asset, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the CSS asset."],
        ),

        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetStyleProperty" => route_descriptor(
            route,
            "command",
            "Set one CSS property for a UIDocument element identified by its required data-acacia-id.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "element",
                    "string",
                    true,
                    "Stable element id from the data-acacia-id attribute.",
                ),
                route_arg(
                    "property",
                    "string",
                    true,
                    "CSS property name, for example width or background-color.",
                ),
                route_arg("value", "string", true, "Serialized CSS value."),
            ],
            "command result",
            vec!["Resolves the element's active declaration and edits that source: inline style, embedded <style>, or linked project-local .css. If the property is missing, creates an explicit #id rule in the last editable stylesheet source. Errors when the element is missing, the property/value is invalid, or the element lacks an id needed for a new explicit rule. Journaled for undo/redo and reimports the owning UIDocument asset."],
        ),

        "Acacia.Editor.Assets.NodeAssets.SetNodeField" => route_descriptor(
            route,
            "command",
            "Edit one local node field inside a Node asset source file.",
            vec![
                route_arg("asset", "string AssetId", true, "Node asset id."),
                route_arg("node", "string NodeId", true, "Local node id inside the asset."),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Node field: name, active, or order.",
                ),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            vec!["Errors when the asset is not a Node asset source, the node is missing, the field is unsupported, or the value is invalid. Journaled for undo/redo and reimports the asset."],
        ),

        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.InsertElementTemplate" => route_descriptor(
            route,
            "command+value",
            "Insert one authored HTML/CSS UI element template into a UIDocument. The inserted element receives an explicit data-acacia-id and the matching CSS class/style block.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "parent",
                    "string",
                    false,
                    "Parent data-acacia-id. Empty or omitted inserts under <body>.",
                ),
                route_arg(
                    "template",
                    "string",
                    true,
                    "Template key: panel, label, button, image, or video.",
                ),
            ],
            "string inserted data-acacia-id",
            vec!["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the parent element is missing, the template key is unknown, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),

        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds" => route_descriptor(
            route,
            "command",
            "Explicitly rewrite an imported UIDocument source to add stable data-acacia-id attributes for strict hierarchy authoring.",
            vec![route_arg("asset", "string AssetId", true, "UIDocument asset id.")],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, existing data-acacia-id values are duplicated, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),

        "Acacia.Editor.Assets.EditorAssets.StartAssetEditing"
        | "Acacia.Editor.Assets.EditorAssets.StopAssetEditing" => route_descriptor(
            route,
            "command",
            "Record an asset-editing batch boundary.",
            Vec::new(),
            "no-op command result",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
}

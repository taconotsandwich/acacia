use super::super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {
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

        _ => return None,
    };
    Some(descriptor)
}

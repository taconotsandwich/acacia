use super::super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {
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

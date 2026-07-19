use super::super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {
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

        "Acacia.Editor.UI.UIDocuments.InsertElementTemplate" => route_descriptor(
            route,
            "command+value",
            "Insert one authored HTML/custom element into a UIDocument. Built-in descriptor keys receive default classes/CSS; any other valid tag is inserted generically. Every element receives an explicit data-acacia-id.",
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
                    "Built-in descriptor key (panel, label, button, image, input, toggle, slider, video) or any valid HTML/custom tag name.",
                ),
            ],
            "string inserted data-acacia-id",
            vec!["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the parent element is missing, the tag name is invalid, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),

        "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds" => route_descriptor(
            route,
            "command",
            "Explicitly rewrite an imported UIDocument source to add stable data-acacia-id attributes for strict hierarchy authoring.",
            vec![route_arg("asset", "string AssetId", true, "UIDocument asset id.")],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, existing data-acacia-id values are duplicated, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),

        _ => return None,
    };
    Some(descriptor)
}

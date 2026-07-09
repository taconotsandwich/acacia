use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.World.WorldDocument.Current" => route_descriptor(
            route,
            "query",
            "Return the active world document, or null when no world document is loaded.",
            Vec::new(),
            "object WorldDocument { id, path, name } | null",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldDocument.New" => route_descriptor(
            route,
            "command+value",
            "Create a new empty world document as the active document. Held in memory until saved.",
            vec![route_arg(
                "path",
                "string",
                false,
                "Project-relative path for the new world document.",
            )],
            "object WorldDocument { id, path, name }",
            Vec::new(),
        ),

        "Acacia.Editor.World.WorldDocument.Open" => route_descriptor(
            route,
            "command+value",
            "Open a project-relative world document as the active document.",
            vec![route_arg(
                "path",
                "string",
                true,
                "Project-relative path to the .acacia world file to load.",
            )],
            "object WorldDocument { id, path, name }",
            vec!["Errors if no project is open, or the path escapes the project or does not exist."],
        ),

        "Acacia.Editor.World.WorldDocument.Save" => route_descriptor(
            route,
            "command",
            "Save the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "command result",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),

        "Acacia.Editor.World.WorldDocument.SaveAs" => route_descriptor(
            route,
            "command",
            "Repoint the addressed active world document at a new project-relative path and save it there.",
            vec![
                route_arg(
                    "id",
                    "string",
                    true,
                    "World document id. Must match the active document path.",
                ),
                route_arg(
                    "path",
                    "string",
                    true,
                    "Project-relative destination path for the world document.",
                ),
            ],
            "command result",
            vec!["Errors when no world document is loaded, the id is not active, or the path escapes the project."],
        ),

        "Acacia.Editor.World.WorldDocument.Close" => route_descriptor(
            route,
            "command",
            "Close the addressed active world document and clear the loaded world.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "command result",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),

        "Acacia.Editor.World.WorldDocument.Path" => route_descriptor(
            route,
            "query",
            "Return the project-relative path for the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "string",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),

        "Acacia.Editor.World.WorldDocument.Name" => route_descriptor(
            route,
            "query",
            "Return the display name for the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "string",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),

        "Acacia.Editor.World.WorldDocument.IsDirty" => route_descriptor(
            route,
            "query",
            "Return whether the addressed active world document has unsaved authored-node changes.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "bool",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),

        "Acacia.Editor.World.WorldDocument.Roots" => route_descriptor(
            route,
            "query",
            "Return root node ids for the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "list<string>",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        _ => return None,
    };
    Some(descriptor)
}

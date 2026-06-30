use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.Service.Jobs.EnqueueImportAsset" => route_descriptor(
            route,
            "command+value",
            "Create an import-asset job without running it.",
            vec![
                route_arg("path", "string", true, "Project-relative asset path."),
                route_arg("label", "string", false, "Optional job label."),
            ],
            "u64 EditorJobId",
            vec!["Call Acacia.Editor.Service.Jobs.Run with the returned id, or RunNext to run the oldest queued job."],
        ),

        "Acacia.Editor.Service.Jobs.RunNext" => route_descriptor(
            route,
            "command",
            "Run the next queued editor service job.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Service.Jobs.Run" => route_descriptor(
            route,
            "command",
            "Run a specific editor service job.",
            vec![route_arg("id", "u64", true, "Editor job id.")],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Service.Jobs.List" => route_descriptor(
            route,
            "query",
            "List queued/completed editor service jobs.",
            Vec::new(),
            "list<EditorJobSnapshot>",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
}

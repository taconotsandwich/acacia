use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.Packages.EnginePackages.GetPackages" => route_descriptor(
            route,
            "query",
            "Return the engine package catalog and the open project's requested/resolved package state.",
            Vec::new(),
            "object { requested: list<string>, enabled: list<string>, packages: list<EnginePackage> }",
            vec!["`engine` is required and appears only in the resolved enabled list, never in requested."],
        ),

        "Acacia.Editor.Packages.EnginePackages.SetEnabled" => route_descriptor(
            route,
            "command+value",
            "Replace the open project's requested optional engine packages.",
            vec![route_arg(
                "enabled",
                "list<string>",
                true,
                "Requested optional package IDs. Do not include the required `engine` package.",
            )],
            "object { requested: list<string>, enabled: list<string> }",
            vec!["Validates IDs and dependency closure through the shared engine package catalog before writing acacia.toml."],
        ),
        _ => return None,
    };
    Some(descriptor)
}

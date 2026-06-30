use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.Headless.Snapshot" => route_descriptor(
            route,
            "query",
            "Return one compact editor state snapshot for agent synchronization.",
            Vec::new(),
            "object HeadlessSnapshot",
            vec!["Use this after mutating commands to re-sync project, world, asset, selection, console, dirty, and undo state."],
        ),

        "Acacia.Editor.Headless.DescribeRoute" => route_descriptor(
            route,
            "query",
            "Describe one headless editor route, including argument schema and return shape.",
            vec![route_arg("route", "string", true, "Route API id to describe.")],
            "object RouteDescriptor",
            Vec::new(),
        ),

        "Acacia.Editor.Headless.DescribeRoutes" => route_descriptor(
            route,
            "query",
            "Return descriptors for every Rust-backed headless editor route.",
            Vec::new(),
            "list<RouteDescriptor>",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
}

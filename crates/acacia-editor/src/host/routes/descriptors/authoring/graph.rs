use super::super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let transaction_note = "Authored changes are validated and committed through one editor Graph transaction; this route accepts neither raw Graph documents nor source bytes.";
    let descriptor = match route {
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Authoring.Graph.CreateShaderGraph" => route_descriptor(
            route,
            "command",
            "Create, import, select, and open an authored Shader Graph .acaciadata asset.",
            vec![route_arg(
                "name",
                "string",
                true,
                "Asset name; the editor creates it under assets/graphs.",
            )],
            "object: { assetId, snapshot }",
            vec![
                "Available only when both the Graph and render packages are enabled.",
                "The created file uses type = \"Graph\"; Graph source is never a runtime asset.",
            ],
        ),
        "Acacia.Editor.Authoring.Graph.Open" => route_descriptor(
            route,
            "command",
            "Open an authored type = \"Graph\" asset in the editor Graph session.",
            vec![route_arg(
                "asset",
                "string",
                true,
                "Asset UUID for an authored Graph source.",
            )],
            "Graph snapshot object",
            vec!["Compiled runtime assets cannot be opened for authoring through this route."],
        ),
        "Acacia.Editor.Authoring.Graph.Reload" => route_descriptor(
            route,
            "command",
            "Reload the open Graph from disk after an external edit or conflict.",
            Vec::new(),
            "Graph snapshot object",
            vec!["Transient viewport and valid stable-ID selection state are preserved."],
        ),
        "Acacia.Editor.Authoring.Graph.Close" => route_descriptor(
            route,
            "command",
            "Close the current editor Graph session without modifying its asset.",
            Vec::new(),
            "null",
            vec!["This closes editor-owned authoring state only."],
        ),
        "Acacia.Editor.Authoring.Graph.Snapshot" => route_descriptor(
            route,
            "query",
            "Read the current immutable editor Graph snapshot, transient view state, diagnostics, import status, and domain-owned node creation options.",
            Vec::new(),
            "Graph snapshot object, or null when no Graph is open",
            vec![
                "The value contains a cloned document model but no raw source bytes or write handle.",
                "Reading this route never changes authoring or runtime state.",
            ],
        ),
        "Acacia.Editor.Authoring.Graph.Select" => route_descriptor(
            route,
            "command",
            "Select, toggle, or clear an element in the open Graph's transient editor view.",
            vec![
                route_arg(
                    "kind",
                    "string",
                    false,
                    "Element kind: node, port, edge, variable, group, or note; required when id is supplied.",
                ),
                route_arg(
                    "id",
                    "string|null",
                    false,
                    "Stable element UUID; omit or pass null to clear selection.",
                ),
                route_arg(
                    "additive",
                    "bool",
                    false,
                    "Toggle this element without first clearing the selection (default false).",
                ),
            ],
            "object: { pan, zoom, selection, primary }",
            vec!["Selection is transient view state and never dirties or serializes the Graph."],
        ),
        "Acacia.Editor.Authoring.Graph.CreateNode" => route_descriptor(
            route,
            "command",
            "Create one node using a kind supplied by the open Graph domain.",
            vec![
                route_arg(
                    "kind",
                    "string",
                    true,
                    "Domain node kind key or supported palette alias.",
                ),
                route_arg(
                    "position",
                    "[f64;2]",
                    true,
                    "Graph-space [x, y] position.",
                ),
            ],
            "Graph edit outcome object",
            vec![transaction_note],
        ),
        "Acacia.Editor.Authoring.Graph.MoveNode" => route_descriptor(
            route,
            "command",
            "Commit the final graph-space position of one node after a drag gesture.",
            vec![
                route_arg("node", "string", true, "Stable node UUID."),
                route_arg(
                    "position",
                    "[f64;2]",
                    true,
                    "Final graph-space [x, y] position.",
                ),
            ],
            "Graph edit outcome object",
            vec![
                transaction_note,
                "Interactive drag previews stay local; pointer release calls this route once.",
            ],
        ),
        "Acacia.Editor.Authoring.Graph.DeleteSelection" => route_descriptor(
            route,
            "command",
            "Delete the current stable-ID Graph selection atomically, including required incident-edge cleanup.",
            Vec::new(),
            "Graph edit outcome object, or null when selection is empty",
            vec![transaction_note],
        ),
        "Acacia.Editor.Authoring.Graph.ConnectPorts" => route_descriptor(
            route,
            "command",
            "Connect one output and one input port; a full single-capacity input is replaced atomically.",
            vec![
                route_arg("from", "string", true, "Stable UUID of either endpoint port."),
                route_arg("to", "string", true, "Stable UUID of the other endpoint port."),
            ],
            "Graph edit outcome object",
            vec![transaction_note],
        ),
        "Acacia.Editor.Authoring.Graph.DisconnectEdge" => route_descriptor(
            route,
            "command",
            "Disconnect one edge by stable ID.",
            vec![route_arg("edge", "string", true, "Stable edge UUID.")],
            "Graph edit outcome object",
            vec![transaction_note],
        ),
        "Acacia.Editor.Authoring.Graph.SetNodeProperty" => route_descriptor(
            route,
            "command",
            "Parse text according to an existing node property's GraphValue kind and commit the typed value.",
            vec![
                route_arg("node", "string", true, "Stable node UUID."),
                route_arg(
                    "property",
                    "string",
                    true,
                    "Canonical property descriptor key.",
                ),
                route_arg(
                    "value",
                    "string",
                    true,
                    "Control text parsed using the property's existing typed value kind.",
                ),
            ],
            "Graph edit outcome object",
            vec![
                transaction_note,
                "Structured list/map properties require a dedicated typed editor control and are rejected here.",
            ],
        ),
        "Acacia.Editor.Authoring.Graph.SetViewport" => route_descriptor(
            route,
            "command",
            "Set transient pan and zoom for the open editor Graph view.",
            vec![
                route_arg("pan", "[f64;2]", true, "View-space [x, y] pan."),
                route_arg(
                    "zoom",
                    "f64",
                    true,
                    "Positive finite zoom; the view clamps it to its supported range.",
                ),
            ],
            "object: { pan, zoom, selection, primary }",
            vec!["Viewport state never dirties or serializes the authored Graph."],
        ),
        "Acacia.Editor.Authoring.Graph.FrameSelection" => route_descriptor(
            route,
            "command",
            "Frame the selected Graph elements, or the whole graph when selection is empty.",
            Vec::new(),
            "object: { pan, zoom, selection, primary }",
            vec!["Framing changes transient editor view state only."],
        ),
        _ => return None,
    };
    Some(descriptor)
}

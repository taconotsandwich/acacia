//! The MCP tool surface (7 tools, well under 10) and the mapping from each tool
//! call to a live-control request. `editor.dispatch` is the real surface -- it
//! reaches the editor host routes plus live Viewport/Game View shell routes -- and
//! the rest are convenience/live-only sugar. Every tool forwards to the running
//! editor via [`ShellProxy`].

use serde_json::{json, Value};

use crate::proxy::ShellProxy;

const EDITOR_PROTOCOL_V1: u64 = 1;

/// The `tools/list` payload: each tool's name, description, and JSON-Schema input.
pub fn tool_list() -> Value {
    json!([
        {
            "name": "editor.dispatch",
            "description": "Dispatch any editor host route or live Viewport/Game View route against the LIVE running editor; edits repaint the window. Use editor.describe to discover host routes and their arguments.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "api": { "type": "string", "description": "Route name, e.g. Acacia.Editor.World.WorldNodes.CreateNode" },
                    "arguments": { "type": "object", "description": "Route arguments (ordinary JSON)." },
                    "command": { "type": "boolean", "description": "Dispatch as a command with no expected return value." }
                },
                "required": ["api"]
            }
        },
        {
            "name": "editor.describe",
            "description": "Describe one editor route (its arguments and return shape), or list every route when no api is given. Self-documentation for editor.dispatch.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "api": { "type": "string", "description": "Route to describe; omit to list all routes." }
                }
            }
        },
        {
            "name": "editor.viewport.render_frame",
            "description": "Capture the LIVE authoring Viewport as a PNG image, optionally at a requested size.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "width": { "type": "integer", "description": "Optional capture width in pixels." },
                    "height": { "type": "integer", "description": "Optional capture height in pixels." }
                }
            }
        },
        {
            "name": "editor.game_view.render_frame",
            "description": "Capture the LIVE Game View as a PNG image using the runtime camera stack, optionally at a requested size.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "width": { "type": "integer", "description": "Optional capture width in pixels." },
                    "height": { "type": "integer", "description": "Optional capture height in pixels." }
                }
            }
        },
        {
            "name": "editor.game_view.play",
            "description": "Drive the visible Game View play mode: enter starts simulation, exit returns to edit mode, state reports whether play is active.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["enter", "exit", "state"], "description": "Play action (default: state)." }
                }
            }
        },
        {
            "name": "editor.select",
            "description": "Select a world node by node id (sugar over Selection.Set).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string", "description": "World node id to select." }
                },
                "required": ["node"]
            }
        },
        {
            "name": "editor.set_property",
            "description": "Set one inspector property on a node (sugar over Inspector.SetValue).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string", "description": "World node id." },
                    "componentType": { "type": "string", "description": "Component type / stable id." },
                    "path": { "description": "Field path (string field name or structured path)." },
                    "value": { "description": "New value (string, number, bool, or object)." }
                },
                "required": ["node", "componentType", "path", "value"]
            }
        }
    ])
}

/// Map a tool call into the live-control request line, forward it, and shape the
/// reply into an MCP `tools/call` result (`{content, isError}`). Bad arguments or
/// a socket failure become an `isError` text result rather than a protocol error,
/// so the agent sees a readable message.
pub fn call_tool(proxy: &mut ShellProxy, name: &str, arguments: &Value) -> Value {
    let request = match build_request(name, arguments) {
        Ok(request) => request,
        Err(message) => return error_result(&message),
    };
    let reply = match proxy.request(&request) {
        Ok(reply) => reply,
        Err(err) => return error_result(&format!("editor control socket error: {err}")),
    };
    let is_error = !reply.get("error").map(Value::is_null).unwrap_or(true);

    let mut content = Vec::new();
    if is_render_frame_tool(name) && !is_error {
        // Return the frame as an MCP image block, and a text block with the meta
        // (size/luma) but WITHOUT the large base64 payload duplicated as text.
        if let Some(b64) = reply
            .get("value")
            .and_then(|value| value.get("pngBase64"))
            .and_then(Value::as_str)
        {
            content.push(json!({ "type": "image", "data": b64, "mimeType": "image/png" }));
        }
        let meta = strip_png_payload(reply.get("value").cloned().unwrap_or(Value::Null));
        content.push(json!({ "type": "text", "text": meta.to_string() }));
    } else {
        let text = serde_json::to_string_pretty(&reply).unwrap_or_else(|_| reply.to_string());
        content.push(json!({ "type": "text", "text": text }));
    }

    json!({ "content": content, "isError": is_error })
}

/// Build the `{api,arguments,command}` request line for a tool call.
fn build_request(name: &str, args: &Value) -> Result<Value, String> {
    let get_str = |key: &str| args.get(key).and_then(Value::as_str);
    let request = match name {
        "editor.dispatch" => {
            let api = get_str("api").ok_or("editor.dispatch requires a string 'api' argument")?;
            let mut request = json!({ "api": api });
            if let Some(arguments) = args.get("arguments") {
                request["arguments"] = arguments.clone();
            }
            if let Some(command) = args.get("command").and_then(Value::as_bool) {
                request["command"] = json!(command);
            }
            Ok(request)
        }
        "editor.describe" => Ok(match get_str("api") {
            Some(api) => json!({
                "api": "Acacia.Editor.Headless.DescribeRoute",
                "arguments": { "route": api }
            }),
            None => json!({ "api": "Acacia.Editor.Headless.DescribeRoutes" }),
        }),
        "editor.viewport.render_frame" => {
            let mut arguments = serde_json::Map::new();
            if let Some(width) = args.get("width") {
                arguments.insert("width".to_string(), width.clone());
            }
            if let Some(height) = args.get("height") {
                arguments.insert("height".to_string(), height.clone());
            }
            Ok(json!({
                "api": "Acacia.Editor.Viewport.RenderFrame",
                "arguments": Value::Object(arguments)
            }))
        }
        "editor.game_view.render_frame" => {
            let mut arguments = serde_json::Map::new();
            if let Some(width) = args.get("width") {
                arguments.insert("width".to_string(), width.clone());
            }
            if let Some(height) = args.get("height") {
                arguments.insert("height".to_string(), height.clone());
            }
            Ok(json!({
                "api": "Acacia.Editor.GameView.RenderFrame",
                "arguments": Value::Object(arguments)
            }))
        }
        "editor.game_view.play" => {
            let action = get_str("action").unwrap_or("state");
            Ok(json!({
                "api": "Acacia.Editor.GameView.Play",
                "arguments": { "action": action }
            }))
        }
        "editor.select" => {
            let node = get_str("node").ok_or("editor.select requires a string 'node' argument")?;
            Ok(json!({
                "api": "Acacia.Editor.World.Selection.Set",
                "arguments": { "node": node }
            }))
        }
        "editor.set_property" => {
            let node =
                get_str("node").ok_or("editor.set_property requires a string 'node' argument")?;
            let component = get_str("componentType")
                .ok_or("editor.set_property requires a string 'componentType' argument")?;
            let path = args
                .get("path")
                .ok_or("editor.set_property requires a 'path' argument")?;
            let value = args
                .get("value")
                .ok_or("editor.set_property requires a 'value' argument")?;
            Ok(json!({
                "api": "Acacia.Editor.Inspection.Inspector.SetValue",
                "command": true,
                "arguments": {
                    "node": node,
                    "componentType": component,
                    "path": path,
                    "value": value
                }
            }))
        }
        other => Err(format!("unknown tool '{other}'")),
    }?;
    let Value::Object(mut fields) = request else {
        return Err("editor request must be an object".to_string());
    };
    fields.insert("protocolVersion".to_string(), json!(EDITOR_PROTOCOL_V1));
    Ok(Value::Object(fields))
}

/// Replace the (large) base64 PNG payload in a render_frame value with a marker so
/// the text content stays small; the image block already carries the bytes.
fn strip_png_payload(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        if object.contains_key("pngBase64") {
            object.insert(
                "pngBase64".to_string(),
                json!("<returned as image content>"),
            );
        }
    }
    value
}

fn is_render_frame_tool(name: &str) -> bool {
    matches!(
        name,
        "editor.viewport.render_frame" | "editor.game_view.render_frame"
    )
}

/// An `isError` tool result carrying a readable message.
fn error_result(message: &str) -> Value {
    json!({
        "content": [ { "type": "text", "text": message } ],
        "isError": true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_forwards_api_arguments_and_command() {
        let request = build_request(
            "editor.dispatch",
            &json!({ "api": "X.Route", "arguments": { "name": "n" }, "command": true }),
        )
        .unwrap();
        assert_eq!(request["api"], "X.Route");
        assert_eq!(request["protocolVersion"], json!(EDITOR_PROTOCOL_V1));
        assert_eq!(request["arguments"]["name"], "n");
        assert_eq!(request["command"], true);
    }

    #[test]
    fn describe_lists_all_without_api_and_one_with() {
        let all = build_request("editor.describe", &json!({})).unwrap();
        assert_eq!(all["api"], "Acacia.Editor.Headless.DescribeRoutes");
        let one = build_request("editor.describe", &json!({ "api": "Some.Route" })).unwrap();
        assert_eq!(one["api"], "Acacia.Editor.Headless.DescribeRoute");
        assert_eq!(one["arguments"]["route"], "Some.Route");
    }

    #[test]
    fn sugar_tools_map_to_their_routes() {
        let select = build_request("editor.select", &json!({ "node": "n1" })).unwrap();
        assert_eq!(select["api"], "Acacia.Editor.World.Selection.Set");
        assert_eq!(select["arguments"]["node"], "n1");

        let viewport_render =
            build_request("editor.viewport.render_frame", &json!({ "width": 320 })).unwrap();
        assert_eq!(viewport_render["api"], "Acacia.Editor.Viewport.RenderFrame");
        assert_eq!(viewport_render["arguments"]["width"], 320);

        let game_view_render =
            build_request("editor.game_view.render_frame", &json!({ "height": 180 })).unwrap();
        assert_eq!(
            game_view_render["api"],
            "Acacia.Editor.GameView.RenderFrame"
        );
        assert_eq!(game_view_render["arguments"]["height"], 180);

        let play = build_request("editor.game_view.play", &json!({ "action": "enter" })).unwrap();
        assert_eq!(play["api"], "Acacia.Editor.GameView.Play");
        assert_eq!(play["arguments"]["action"], "enter");

        assert!(build_request("editor.render_frame", &json!({})).is_err());
        assert!(build_request("editor.play", &json!({})).is_err());
    }

    #[test]
    fn set_property_requires_all_fields() {
        assert!(build_request("editor.set_property", &json!({ "node": "n1" })).is_err());
        let ok = build_request(
            "editor.set_property",
            &json!({ "node": "n1", "componentType": "C", "path": "field", "value": 3 }),
        )
        .unwrap();
        assert_eq!(ok["api"], "Acacia.Editor.Inspection.Inspector.SetValue");
        assert_eq!(ok["command"], true);
        assert_eq!(ok["arguments"]["node"], "n1");
        assert_eq!(ok["arguments"]["value"], 3);
    }

    #[test]
    fn unknown_tool_is_an_error() {
        assert!(build_request("editor.nope", &json!({})).is_err());
    }

    #[test]
    fn tool_list_exposes_seven_tools_under_the_cap() {
        let tools = tool_list();
        let count = tools.as_array().unwrap().len();
        assert_eq!(count, 7);
        assert!(count < 10);
    }

    #[test]
    fn strip_png_payload_replaces_only_the_base64_field() {
        let stripped = strip_png_payload(json!({
            "width": 4, "nonBlank": true, "pngBase64": "AAAA"
        }));
        assert_eq!(stripped["width"], 4);
        assert_eq!(stripped["nonBlank"], true);
        assert_eq!(stripped["pngBase64"], "<returned as image content>");
    }
}

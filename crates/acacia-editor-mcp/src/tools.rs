//! The MCP tool surface (7 tools, well under 10) and the mapping from each tool
//! call to a live-control request. `editor.dispatch` is the real surface -- it
//! reaches the editor host routes plus live Viewport/Game View shell routes -- and
//! the rest are convenience/live-only sugar. Every tool forwards to the running
//! editor via [`ShellProxy`].

use acacia_editor_protocol::{
    routes::{api, route_spec, validate_live_arguments},
    EditorHostRequest, EditorHostValue,
};
use serde_json::{json, Value};

use crate::proxy::ShellProxy;

/// The `tools/list` payload: each tool's name, description, and JSON-Schema input.
pub fn tool_list() -> Value {
    json!([
        {
            "name": "editor.dispatch",
            "description": "Dispatch any editor host route or live Viewport/Game View route against the LIVE running editor; edits repaint the window. Use editor.describe to discover host routes and their arguments.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "api": { "type": "string", "description": "Canonical route name returned by editor.describe." },
                    "arguments": { "type": "object", "description": "Route arguments (ordinary JSON)." }
                },
                "required": ["api"],
                "additionalProperties": false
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
            "description": "Capture the LIVE authoring Viewport as a PNG image. Omit both dimensions for the current size, or provide width and height together; each must be in 1..=4096.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "width": { "type": "integer", "minimum": 1, "maximum": 4096, "description": "Capture width in pixels; provide together with height." },
                    "height": { "type": "integer", "minimum": 1, "maximum": 4096, "description": "Capture height in pixels; provide together with width." }
                },
                "dependentRequired": { "width": ["height"], "height": ["width"] },
                "additionalProperties": false
            }
        },
        {
            "name": "editor.game_view.render_frame",
            "description": "Capture the LIVE Game View as a PNG image using the runtime camera stack. Omit both dimensions for the current size, or provide width and height together; each must be in 1..=4096.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "width": { "type": "integer", "minimum": 1, "maximum": 4096, "description": "Capture width in pixels; provide together with height." },
                    "height": { "type": "integer", "minimum": 1, "maximum": 4096, "description": "Capture height in pixels; provide together with width." }
                },
                "dependentRequired": { "width": ["height"], "height": ["width"] },
                "additionalProperties": false
            }
        },
        {
            "name": "editor.game_view.play",
            "description": "Drive the visible Game View play mode: enter, stop, pause, resume, step, or query state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["enter", "stop", "pause", "resume", "step", "state"], "description": "Play action (default: state)." }
                },
                "additionalProperties": false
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
    let is_error = !reply.is_success();

    let mut content = Vec::new();
    if is_render_frame_tool(name) && !is_error {
        let value = match reply.value.clone() {
            Some(value) => match serde_json::to_value(value) {
                Ok(value) => value,
                Err(err) => {
                    return error_result(&format!("failed to encode editor response value: {err}"))
                }
            },
            None => Value::Null,
        };
        // Return the frame as an MCP image block, and a text block with the meta
        // (size/luma) but WITHOUT the large base64 payload duplicated as text.
        if let Some(b64) = value.get("pngBase64").and_then(Value::as_str) {
            content.push(json!({ "type": "image", "data": b64, "mimeType": "image/png" }));
        }
        let meta = strip_png_payload(value);
        content.push(json!({ "type": "text", "text": meta.to_string() }));
    } else {
        let text = serde_json::to_string_pretty(&reply)
            .unwrap_or_else(|err| format!("failed to encode editor response: {err}"));
        content.push(json!({ "type": "text", "text": text }));
    }

    json!({ "content": content, "isError": is_error })
}

/// Build the canonical `{api,arguments}` request for a tool call.
fn build_request(name: &str, args: &Value) -> Result<EditorHostRequest, String> {
    let get_str = |key: &str| args.get(key).and_then(Value::as_str);
    match name {
        "editor.dispatch" => {
            let api = get_str("api").ok_or("editor.dispatch requires a string 'api' argument")?;
            let fields = args
                .as_object()
                .ok_or("editor.dispatch arguments must be an object")?;
            if let Some(unexpected) = fields
                .keys()
                .find(|name| name.as_str() != "api" && name.as_str() != "arguments")
            {
                return Err(format!(
                    "editor.dispatch does not accept a '{unexpected}' argument"
                ));
            }
            editor_request(
                api,
                args.get("arguments").cloned().unwrap_or_else(|| json!({})),
            )
        }
        "editor.describe" => match get_str("api") {
            Some(api) => editor_request(api::HEADLESS_DESCRIBE_ROUTE, json!({ "api": api })),
            None => editor_request(api::HEADLESS_DESCRIBE_ROUTES, json!({})),
        },
        "editor.viewport.render_frame" => live_request(api::VIEWPORT_RENDER_FRAME, args.clone()),
        "editor.game_view.render_frame" => live_request(api::GAME_VIEW_RENDER_FRAME, args.clone()),
        "editor.game_view.play" => live_request(api::GAME_VIEW_PLAY, args.clone()),
        "editor.select" => {
            let node = get_str("node").ok_or("editor.select requires a string 'node' argument")?;
            editor_request(api::WORLD_SELECTION_SET, json!({ "node": node }))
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
            editor_request(
                api::INSPECTION_INSPECTOR_SET_VALUE,
                json!({
                    "node": node,
                    "componentType": component,
                    "path": path,
                    "value": value
                }),
            )
        }
        other => Err(format!("unknown tool '{other}'")),
    }
}

fn editor_request(api: impl Into<String>, arguments: Value) -> Result<EditorHostRequest, String> {
    let Value::Object(arguments) = arguments else {
        return Err("editor route arguments must be an object".to_string());
    };
    Ok(EditorHostRequest {
        api: api.into(),
        arguments: arguments
            .into_iter()
            .map(|(name, value)| (name, EditorHostValue::from_json(value)))
            .collect(),
    })
}

fn live_request(api: &'static str, arguments: Value) -> Result<EditorHostRequest, String> {
    let request = editor_request(api, arguments)?;
    let spec = route_spec(api).ok_or_else(|| format!("live route '{api}' is not registered"))?;
    validate_live_arguments(spec, &request.arguments)?;
    Ok(request)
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
#[path = "tests/tools/mod.rs"]
mod tests;

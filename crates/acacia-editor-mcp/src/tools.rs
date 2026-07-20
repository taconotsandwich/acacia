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
mod tests {
    use super::*;

    #[test]
    fn dispatch_forwards_only_api_and_arguments() {
        let request = build_request(
            "editor.dispatch",
            &json!({ "api": "X.Route", "arguments": { "name": "n" } }),
        )
        .unwrap();
        assert_eq!(
            request_json(&request),
            json!({ "api": "X.Route", "arguments": { "name": "n" } })
        );
        assert!(build_request(
            "editor.dispatch",
            &json!({ "api": "X.Route", "command": true })
        )
        .is_err());
    }

    #[test]
    fn describe_lists_all_without_api_and_one_with() {
        let all = build_request("editor.describe", &json!({})).unwrap();
        assert_eq!(all.api, api::HEADLESS_DESCRIBE_ROUTES);
        assert!(all.arguments.is_empty());
        let one = build_request("editor.describe", &json!({ "api": "Some.Route" })).unwrap();
        let one = request_json(&one);
        assert_eq!(one["api"], api::HEADLESS_DESCRIBE_ROUTE);
        assert_eq!(one["arguments"]["api"], "Some.Route");
        assert!(one["arguments"].get("route").is_none());
    }

    #[test]
    fn sugar_tools_map_to_their_routes() {
        let select = build_request("editor.select", &json!({ "node": "n1" })).unwrap();
        let select = request_json(&select);
        assert_eq!(select["api"], api::WORLD_SELECTION_SET);
        assert_eq!(select["arguments"]["node"], "n1");

        let viewport_render = build_request(
            "editor.viewport.render_frame",
            &json!({ "width": 320, "height": 180 }),
        )
        .unwrap();
        let viewport_render = request_json(&viewport_render);
        assert_eq!(viewport_render["api"], api::VIEWPORT_RENDER_FRAME);
        assert_eq!(viewport_render["arguments"]["width"], 320);
        assert_eq!(viewport_render["arguments"]["height"], 180);

        let game_view_render = build_request("editor.game_view.render_frame", &json!({})).unwrap();
        let game_view_render = request_json(&game_view_render);
        assert_eq!(game_view_render["api"], api::GAME_VIEW_RENDER_FRAME);
        assert_eq!(game_view_render["arguments"], json!({}));

        let play = build_request("editor.game_view.play", &json!({ "action": "step" })).unwrap();
        let play = request_json(&play);
        assert_eq!(play["api"], api::GAME_VIEW_PLAY);
        assert_eq!(play["arguments"]["action"], "step");

        assert!(build_request("editor.render_frame", &json!({})).is_err());
        assert!(build_request("editor.play", &json!({})).is_err());
    }

    #[test]
    fn render_sugar_enforces_the_registry_dimension_contract() {
        for tool in [
            "editor.viewport.render_frame",
            "editor.game_view.render_frame",
        ] {
            assert!(build_request(tool, &json!({})).is_ok());
            assert!(build_request(tool, &json!({ "width": 1, "height": 4096 })).is_ok());

            for partial in [json!({ "width": 320 }), json!({ "height": 180 })] {
                let error = build_request(tool, &partial).unwrap_err();
                assert!(error.contains("'width' and 'height' together"));
            }
            for outside_range in [
                json!({ "width": 0, "height": 1 }),
                json!({ "width": 1, "height": 4097 }),
            ] {
                let error = build_request(tool, &outside_range).unwrap_err();
                assert!(error.contains("1..=4096"));
            }
        }
    }

    #[test]
    fn set_property_requires_all_fields() {
        assert!(build_request("editor.set_property", &json!({ "node": "n1" })).is_err());
        let ok = build_request(
            "editor.set_property",
            &json!({ "node": "n1", "componentType": "C", "path": "field", "value": 3 }),
        )
        .unwrap();
        let ok = request_json(&ok);
        assert_eq!(ok["api"], api::INSPECTION_INSPECTOR_SET_VALUE);
        assert_eq!(ok["arguments"]["node"], "n1");
        assert_eq!(ok["arguments"]["value"], 3);
        assert_eq!(ok.as_object().unwrap().len(), 2);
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
        assert!(tools[0]["inputSchema"]["properties"]
            .get("command")
            .is_none());
        for index in [2, 3] {
            assert_eq!(
                tools[index]["inputSchema"]["properties"]["width"]["minimum"],
                1
            );
            assert_eq!(
                tools[index]["inputSchema"]["properties"]["width"]["maximum"],
                4096
            );
            assert_eq!(
                tools[index]["inputSchema"]["dependentRequired"]["width"],
                json!(["height"])
            );
        }
        assert_eq!(
            tools[4]["inputSchema"]["properties"]["action"]["enum"],
            json!(["enter", "stop", "pause", "resume", "step", "state"])
        );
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

    fn request_json(request: &EditorHostRequest) -> Value {
        serde_json::to_value(request).unwrap()
    }
}

//! The MCP tool surface (7 tools, well under 10) and the mapping from each tool
//! call to a live-control request. `editor.dispatch` is the real surface -- it
//! reaches the editor host routes plus live Viewport/Game View shell routes -- and
//! the rest are convenience/live-only sugar. Every tool forwards to the running
//! editor via [`ShellProxy`].

use acacia_editor_protocol::{
    EditorHostRequest, EditorHostValue,
    routes::{RouteArgument, api, route_spec, validate_live_arguments},
};
use rmcp::model::{CallToolResult, ContentBlock, JsonObject, Tool};
use serde_json::{Value, json};

use crate::proxy::ShellProxy;

/// The `tools/list` payload: each tool's name, description, and JSON-Schema input.
///
/// The five route-backed tools generate their `inputSchema` from the route
/// registry so a renamed, retyped or newly required route argument cannot drift
/// away from the advertised schema in silence. `editor.dispatch` and
/// `editor.describe` are meta-tools over the whole registry -- their `api`
/// argument names the route to reach at call time, so no single `RouteSpec`
/// describes them -- and keep small explicit schemas.
pub fn tool_list() -> Vec<Tool> {
    vec![
        Tool::new(
            "editor.dispatch",
            "Dispatch any editor host route or live Viewport/Game View route against the LIVE running editor; edits repaint the window. Use editor.describe to discover host routes and their arguments. A route of kind job answers at once with a jobId; follow it with the Session.Jobs.List route.",
            JsonObject::from_iter([
                ("type".into(), json!("object")),
                (
                    "properties".into(),
                    json!({
                        "api": { "type": "string", "description": "Canonical route name returned by editor.describe." },
                        "arguments": { "type": "object", "description": "Route arguments (ordinary JSON)." }
                    }),
                ),
                ("required".into(), json!(["api"])),
                ("additionalProperties".into(), json!(false)),
            ]),
        ),
        Tool::new(
            "editor.describe",
            "Describe one editor route (its arguments and return shape), or list every route with the registry fingerprint when no api is given; a changed fingerprint means route names or schemas learned earlier may be stale. Self-documentation for editor.dispatch.",
            JsonObject::from_iter([
                ("type".into(), json!("object")),
                (
                    "properties".into(),
                    json!({
                        "api": { "type": "string", "description": "Route to describe; omit to list all routes." }
                    }),
                ),
            ]),
        ),
        Tool::new(
            "editor.viewport.render_frame",
            "Capture the LIVE authoring Viewport as a PNG image. Omit both dimensions for the current size, or provide width and height together; each must be in 1..=4096.",
            render_frame_schema(api::VIEWPORT_RENDER_FRAME),
        ),
        Tool::new(
            "editor.game_view.render_frame",
            "Capture the LIVE Game View as a PNG image using the runtime camera stack. Omit both dimensions for the current size, or provide width and height together; each must be in 1..=4096.",
            render_frame_schema(api::GAME_VIEW_RENDER_FRAME),
        ),
        Tool::new(
            "editor.game_view.play",
            "Drive the visible Game View play mode: enter, stop, pause, resume, step, or query state.",
            route_schema(api::GAME_VIEW_PLAY, PLAY_ARGUMENTS),
        ),
        Tool::new(
            "editor.select",
            "Select a world node by node id (sugar over Selection.Set).",
            route_schema(api::WORLD_SELECTION_SET, SELECT_ARGUMENTS),
        ),
        Tool::new(
            "editor.set_property",
            "Set one inspector property on a node (sugar over Inspector.SetValue).",
            route_schema(api::INSPECTION_INSPECTOR_SET_VALUE, SET_PROPERTY_ARGUMENTS),
        ),
    ]
}

/// One registry argument as a single tool exposes it. Name, description and --
/// unless narrowed here -- type and requiredness come from the route registry;
/// the flags record the two places where `build_request` is stricter than the
/// route it forwards to.
#[derive(Clone, Copy)]
struct ToolArgument {
    /// Argument name in `route_spec(api).arguments`.
    name: &'static str,
    /// `build_request` rejects the call without it even where the route treats
    /// the argument as optional.
    required: bool,
    /// `build_request` reads it with `Value::as_str`, so the tool accepts only
    /// the string half of a wider route type.
    string_only: bool,
}

impl ToolArgument {
    /// Exposed exactly as the registry declares it.
    const fn new(name: &'static str) -> Self {
        Self {
            name,
            required: false,
            string_only: false,
        }
    }

    const fn required(self) -> Self {
        Self {
            name: self.name,
            required: true,
            string_only: self.string_only,
        }
    }

    const fn string_only(self) -> Self {
        Self {
            name: self.name,
            required: self.required,
            string_only: true,
        }
    }
}

const RENDER_FRAME_ARGUMENTS: &[ToolArgument] =
    &[ToolArgument::new("width"), ToolArgument::new("height")];

const PLAY_ARGUMENTS: &[ToolArgument] = &[ToolArgument::new("action")];

/// The route also takes `nodes`, which this sugar does not forward, and treats
/// `node` as optional, which `build_request` does not.
const SELECT_ARGUMENTS: &[ToolArgument] = &[ToolArgument::new("node").required()];

/// The route accepts an object descriptor for `componentType`; the tool reads it
/// as a string.
const SET_PROPERTY_ARGUMENTS: &[ToolArgument] = &[
    ToolArgument::new("node"),
    ToolArgument::new("componentType").string_only(),
    ToolArgument::new("path"),
    ToolArgument::new("value"),
];

/// A render-frame schema: the registry arguments plus the two rules the registry
/// keeps outside `ty` -- the 1..=4096 bounds and the "both or neither" pairing
/// that `validate_live_arguments` enforces on every call.
fn render_frame_schema(api: &str) -> JsonObject {
    let mut schema = route_schema(api, RENDER_FRAME_ARGUMENTS);
    for name in ["width", "height"] {
        let property = &mut schema["properties"][name];
        property["minimum"] = json!(1);
        property["maximum"] = json!(4096);
    }
    schema.insert(
        "dependentRequired".into(),
        json!({ "width": ["height"], "height": ["width"] }),
    );
    schema
}

/// Build a tool's `inputSchema` from the registry entry for `api`, exposing the
/// arguments the tool actually forwards. Properties keep registry order for
/// `required`; unexposed route arguments are left out entirely.
fn route_schema(api: &str, exposed: &[ToolArgument]) -> JsonObject {
    let spec = route_spec(api).unwrap_or_else(|| panic!("route '{api}' is not registered"));
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();
    for argument in spec.arguments {
        let Some(exposure) = exposed.iter().find(|item| item.name == argument.name) else {
            continue;
        };
        properties.insert(
            argument.name.to_string(),
            property_schema(argument, *exposure),
        );
        if argument.required || exposure.required {
            required.push(Value::from(argument.name));
        }
    }
    let mut schema = JsonObject::from_iter([
        ("type".into(), json!("object")),
        ("properties".into(), Value::Object(properties)),
        ("additionalProperties".into(), json!(false)),
    ]);
    if !required.is_empty() {
        schema.insert("required".into(), Value::Array(required));
    }
    schema
}

/// One property of a generated schema: the registry description always, plus a
/// `type` and an `enum` when the registry's `ty` pins them down.
fn property_schema(argument: &RouteArgument, exposure: ToolArgument) -> Value {
    let mut property = serde_json::Map::new();
    let ty = if exposure.string_only {
        Some("string")
    } else {
        schema_type(argument.ty)
    };
    if let Some(ty) = ty {
        property.insert("type".to_string(), Value::from(ty));
    }
    if let Some(alternatives) = enum_values(argument.ty) {
        property.insert("enum".to_string(), Value::Array(alternatives));
    }
    property.insert("description".to_string(), Value::from(argument.description));
    Value::Object(property)
}

/// The JSON-Schema `type` for a registry `ty`. The registry spells JSON shapes
/// in prose -- `"string NodeId"`, `"u32"`, `"list<string NodeId>"`,
/// `"object { stableId?: string }"`, `"[f64;2]"`, `"string: begin | update"` --
/// so the leading token decides and the rest is documentation for the agent.
/// A type with top-level alternatives (`"string | object { value: string }"`)
/// and an unrecognised type both map to `None`, leaving the property without a
/// `type` keyword: any single choice there would reject calls the route accepts,
/// and quietly defaulting to `"string"` is how a generated schema starts lying.
fn schema_type(ty: &str) -> Option<&'static str> {
    let base = ty.split(':').next().unwrap_or(ty).trim();
    if has_alternatives(base) {
        return None;
    }
    let head = base
        .split(|c: char| c.is_whitespace() || matches!(c, '<' | '[' | '{' | '('))
        .next()
        .unwrap_or_default();
    match head {
        "string" => Some("string"),
        "bool" => Some("boolean"),
        "u32" | "u64" | "i32" | "i64" => Some("integer"),
        "f32" | "f64" | "number" => Some("number"),
        "list" => Some("array"),
        "object" => Some("object"),
        // Fixed-length tuples spelled in Rust syntax: `[f64;2]`, `[f64;3]`.
        "" if base.starts_with('[') => Some("array"),
        _ => None,
    }
}

/// The JSON-Schema `enum` for the two ways the registry spells a closed set of
/// strings: `"string: enter | stop | state"` and `"string (cube | sphere)"`.
/// A parenthesised note such as `"list<number>[4] (RGBA)"` lists nothing.
fn enum_values(ty: &str) -> Option<Vec<Value>> {
    let (head, alternatives) = match ty.split_once(':') {
        Some(split) => split,
        None => {
            let (head, tail) = ty.split_once('(')?;
            (head, tail.strip_suffix(')')?)
        }
    };
    if head.trim() != "string" || !alternatives.contains('|') {
        return None;
    }
    Some(
        alternatives
            .split('|')
            .map(|alternative| Value::from(alternative.trim()))
            .collect(),
    )
}

/// Whether `ty` offers more than one JSON shape: a `|` outside every `<>`, `()`,
/// `{}` and `[]` group.
fn has_alternatives(ty: &str) -> bool {
    let mut depth = 0usize;
    for character in ty.chars() {
        match character {
            '<' | '(' | '{' | '[' => depth += 1,
            '>' | ')' | '}' | ']' => depth = depth.saturating_sub(1),
            '|' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

/// Forward a validated tool call and shape its reply into an MCP `tools/call`
/// result. Socket failures become `isError` text results so the caller sees the
/// failure message.
pub async fn call_tool(
    proxy: &ShellProxy,
    name: &str,
    request: &EditorHostRequest,
) -> CallToolResult {
    let reply = match proxy.request(request).await {
        Ok(reply) => reply,
        Err(err) => return error_result(&format!("editor control socket error: {err}")),
    };
    let is_error = !reply.is_success();

    let mut content = Vec::new();
    if is_render_frame_tool(name) && !is_error {
        let value = match reply.value {
            Some(value) => match serde_json::to_value(value) {
                Ok(value) => value,
                Err(err) => {
                    return error_result(&format!("failed to encode editor response value: {err}"));
                }
            },
            None => Value::Null,
        };
        // Return the frame as an MCP image block, and a text block with the meta
        // (size/luma) but WITHOUT the large base64 payload duplicated as text.
        if let Some(b64) = value.get("pngBase64").and_then(Value::as_str) {
            content.push(ContentBlock::image(b64, "image/png"));
        }
        let meta = strip_png_payload(value);
        content.push(ContentBlock::text(meta.to_string()));
    } else {
        let text = match serde_json::to_string_pretty(&reply) {
            Ok(text) => text,
            Err(err) => return error_result(&format!("failed to encode editor response: {err}")),
        };
        content.push(ContentBlock::text(text));
    }

    if is_error {
        CallToolResult::error(content)
    } else {
        CallToolResult::success(content)
    }
}

/// Build the canonical `{api,arguments}` request for a tool call.
pub fn build_request(name: &str, args: &Value) -> Result<EditorHostRequest, String> {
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
        "editor.describe" => match args.get("api") {
            Some(Value::String(api)) => {
                editor_request(api::HEADLESS_DESCRIBE_ROUTE, json!({ "api": api }))
            }
            Some(_) => {
                Err("editor.describe requires a string 'api' argument when provided".to_string())
            }
            None => editor_request(api::HEADLESS_DESCRIBE_ROUTES, json!({})),
        },
        "editor.viewport.render_frame" => live_request(api::VIEWPORT_RENDER_FRAME, args.clone()),
        "editor.game_view.render_frame" => live_request(api::GAME_VIEW_RENDER_FRAME, args.clone()),
        "editor.game_view.play" => live_request(api::GAME_VIEW_PLAY, args.clone()),
        "editor.select" => {
            validate_exposed_arguments(name, args, SELECT_ARGUMENTS)?;
            let node = get_str("node").ok_or("editor.select requires a string 'node' argument")?;
            editor_request(api::WORLD_SELECTION_SET, json!({ "node": node }))
        }
        "editor.set_property" => {
            validate_exposed_arguments(name, args, SET_PROPERTY_ARGUMENTS)?;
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

fn validate_exposed_arguments(
    name: &str,
    args: &Value,
    exposed: &[ToolArgument],
) -> Result<(), String> {
    let fields = args
        .as_object()
        .ok_or_else(|| format!("{name} arguments must be an object"))?;
    if let Some(unexpected) = fields
        .keys()
        .find(|key| !exposed.iter().any(|argument| argument.name == key.as_str()))
    {
        return Err(format!("{name} does not accept a '{unexpected}' argument"));
    }
    Ok(())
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
fn error_result(message: &str) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

#[cfg(test)]
#[path = "tests/tools/mod.rs"]
mod tests;

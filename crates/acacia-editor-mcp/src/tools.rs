use acacia_editor_client::EditorClient;
use acacia_editor_protocol::{
    EditorHostRequest,
    agentic::{self, AgenticJobStatus, ListArguments, ObserveArguments, RunArguments},
};
use rmcp::model::{CallToolResult, ContentBlock, Tool};
use serde_json::{Value, json};

pub fn tool_list() -> Vec<Tool> {
    let call = json!({"type":"object","properties":{"operation":{"type":"string","description":"Loaded operation name from editor.list."},"args":{"type":"object","description":"Typed operation arguments."}},"required":["operation"],"additionalProperties":false});
    [
        ("editor.list", "Search the selected host's loaded operations. Request one operation with schema=true for typed inputs and outputs. Results are paginated.", json!({"query":{"type":"string","description":"Search name and description."},"operation":{"type":"string","description":"Exact operation to describe."},"schema":{"type":"boolean","description":"Include schemas; defaults to false."},"offset":{"type":"integer","minimum":0,"description":"Offset from nextOffset."},"limit":{"type":"integer","minimum":1,"maximum":500,"description":"Maximum descriptors, default 100."}})),
        ("editor.run", "Submit one operation or an ordered batch and return its jobId immediately. Observe that job until its status is terminal: succeeded, failed, cancelled, abandoned or interrupted. jobs.cancel, jobs.artifact and session.status answer at once instead. Batches await each step and stop on the first failure; previous edits remain applied unless atomic is set. A truncated result names an artifact to read with jobs.artifact; never replay an edit with an uncertain outcome.", json!({"operation":{"type":"string","description":"Loaded operation name."},"args":{"type":"object","description":"Typed arguments."},"batch":{"type":"array","items":call,"minItems":1,"maxItems":128,"description":"Sequential calls instead of operation and args."},"maxBytes":{"type":"integer","minimum":1024,"maximum":8388608,"description":"Text budget, default 65536 bytes; images have a separate 8 MiB allowance."},"atomic":{"type":"boolean","description":"Run every step in one tick as one undo step, and take them all back if one fails. Jobs, tools that await and operations that cannot be undone are refused."},"expectRevision":{"type":"integer","minimum":0,"description":"Start only if the world is at this revision, the one session.status and world.changed report; otherwise fail with code conflict."}})),
        ("editor.observe", "Read bounded session events. Carry cursor forward; gap=true means events were evicted. A cursor from another session is rejected. Pass jobId to read retained status and results, including after reconnecting or after the session has ended. Cancel through editor.run with operation jobs.cancel.", json!({"jobId":{"type":"string","description":"Session-qualified invocation ID returned by editor.run; terminal results are retained within bounded session history."},"topic":{"type":"string","description":"Exact event topic, or * for all events."},"cursor":{"type":"string","description":"Cursor from the previous page."},"limit":{"type":"integer","minimum":1,"maximum":128,"description":"Maximum events, default 64."},"waitMs":{"type":"integer","minimum":0,"maximum":30000,"description":"Wait up to this many milliseconds for events."}})),
    ].into_iter().map(|(name, description, properties)| {
        let mut schema = json!({"type":"object","properties":properties,"additionalProperties":false});
        if name == "editor.run" { schema["oneOf"] = json!([{"required":["operation"],"not":{"required":["batch"]}},{"required":["batch"],"not":{"anyOf":[{"required":["operation"]},{"required":["args"]}]}}]); }
        Tool::new(name, description, schema.as_object().cloned().unwrap_or_default())
    }).collect()
}

pub fn build_request(name: &str, args: &Value) -> Result<EditorHostRequest, String> {
    let api = match name {
        "editor.list" => {
            serde_json::from_value::<ListArguments>(args.clone())
                .map_err(|error| error.to_string())?;
            "agentic.list"
        }
        "editor.run" => {
            serde_json::from_value::<RunArguments>(args.clone())
                .map_err(|error| error.to_string())?
                .calls()
                .map_err(|error| error.to_string())?;
            "agentic.run"
        }
        "editor.observe" => {
            serde_json::from_value::<ObserveArguments>(args.clone())
                .map_err(|error| error.to_string())?;
            "agentic.observe"
        }
        _ => return Err(format!("Unknown tool '{name}'")),
    };
    agentic::request(api, args.clone())
}

pub async fn call_tool(
    client: &mut EditorClient,
    _name: &str,
    request: &EditorHostRequest,
) -> CallToolResult {
    let arguments = match serde_json::to_value(&request.arguments) {
        Ok(value) => value,
        Err(error) => return error_result(&error.to_string()),
    };
    let response = match client.invoke(&request.api, arguments).await {
        Ok(response) => response,
        Err(error) => return error_result(&error),
    };
    let mut value = match serde_json::to_value(&response.value) {
        Ok(value) => value,
        Err(error) => return error_result(&error.to_string()),
    };
    if response.value.is_none() {
        value = json!(response);
    }
    let failed = !response.is_success()
        || AgenticJobStatus::of_page(&value)
            .is_some_and(|status| status.is_terminal() && status != AgenticJobStatus::Succeeded);
    let mut content = Vec::new();
    extract_images(&mut value, &mut content);
    content.push(ContentBlock::text(value.to_string()));
    if failed {
        CallToolResult::error(content)
    } else {
        CallToolResult::success(content)
    }
}

fn extract_images(value: &mut Value, content: &mut Vec<ContentBlock>) {
    match value {
        Value::Object(object) => {
            if object.get("pngBase64").is_some_and(Value::is_string) {
                let Some(Value::String(data)) = object.remove("pngBase64") else {
                    unreachable!()
                };
                content.push(ContentBlock::image(data, "image/png"));
                object.insert("imageContentIndex".into(), json!(content.len() - 1));
            }
            for value in object.values_mut() {
                extract_images(value, content);
            }
        }
        Value::Array(array) => {
            for value in array {
                extract_images(value, content);
            }
        }
        _ => {}
    }
}

fn error_result(message: &str) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

#[cfg(test)]
#[path = "tests/tools/mod.rs"]
mod tests;

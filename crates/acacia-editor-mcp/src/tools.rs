use acacia_editor_client::EditorClient;
use acacia_editor_protocol::{
    EditorHostRequest,
    agentic::{self, AgenticJobStatus, ListArguments, ObserveArguments, RunArguments},
};
use rmcp::model::{CallToolResult, ContentBlock, Tool};
use serde_json::{Value, json};

pub fn tool_list() -> Vec<Tool> {
    agentic::editor_tool_definitions()
        .into_iter()
        .map(|def| {
            Tool::new(
                def.name,
                def.description,
                def.schema.as_object().cloned().unwrap_or_default(),
            )
        })
        .collect()
}

pub fn build_request(name: &str, args: &Value) -> Result<EditorHostRequest, String> {
    let api = match name {
        "editor.list" => {
            serde_json::from_value::<ListArguments>(args.clone()).map_err(|error| error.to_string())?;
            acacia_editor_protocol::routes::api::AGENTIC_LIST
        }
        "editor.run" => {
            serde_json::from_value::<RunArguments>(args.clone())
                .map_err(|error| error.to_string())?
                .calls()
                .map_err(|error| error.to_string())?;
            acacia_editor_protocol::routes::api::AGENTIC_RUN
        }
        "editor.observe" => {
            serde_json::from_value::<ObserveArguments>(args.clone()).map_err(|error| error.to_string())?;
            acacia_editor_protocol::routes::api::AGENTIC_OBSERVE
        }
        _ => return Err(format!("Unknown tool '{name}'")),
    };
    agentic::request(api, args.clone()).map_err(|error| error.to_string())
}

pub async fn call_tool(client: &mut EditorClient, _name: &str, request: &EditorHostRequest) -> CallToolResult {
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

use std::fmt;

use acacia_editor_protocol::{
    agentic::{self, ListArguments, ObserveArguments, RunArguments},
    jobs::JobStatus,
};
use rmcp::model::{CallToolResult, ContentBlock, Tool};
use serde_json::{Value, json};

use crate::host::ToolHost;

/// One call of a tool, its arguments known to be ones the tool takes.
#[derive(Clone, Debug)]
pub enum ToolCall {
    List(ListArguments),
    Run(RunArguments),
    Observe(ObserveArguments),
}

/// Why an invocation is no call of a tool.
#[derive(Debug)]
pub enum ToolRequestError {
    UnknownTool { name: String },
    InvalidArguments(serde_json::Error),
    InvalidRunCalls { code: String, message: String },
}

impl fmt::Display for ToolRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTool { name } => write!(f, "Unknown tool '{name}'"),
            Self::InvalidArguments(source) => write!(f, "{source}"),
            Self::InvalidRunCalls { code, message } => write!(f, "{code}: {message}"),
        }
    }
}

impl std::error::Error for ToolRequestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidArguments(source) => Some(source),
            Self::UnknownTool { .. } | Self::InvalidRunCalls { .. } => None,
        }
    }
}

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

impl ToolCall {
    /// The call of tool `name` with the arguments a client sent, which a refused
    /// call never brings to a host.
    pub(crate) fn parse(name: &str, arguments: Value) -> Result<Self, ToolRequestError> {
        let call = match name {
            "list" => serde_json::from_value(arguments).map(Self::List),
            "run" => serde_json::from_value(arguments).map(Self::Run),
            "observe" => serde_json::from_value(arguments).map(Self::Observe),
            _ => return Err(ToolRequestError::UnknownTool { name: name.to_owned() }),
        }
        .map_err(ToolRequestError::InvalidArguments)?;
        if let Self::Run(run) = &call {
            run.clone().calls().map_err(|error| ToolRequestError::InvalidRunCalls {
                code: error.code,
                message: error.message,
            })?;
        }
        Ok(call)
    }
}

/// Have `host` answer `call`, as the result its client reads.
pub async fn call_tool(host: &dyn ToolHost, call: ToolCall) -> CallToolResult {
    let response = match host.answer(call).await {
        Ok(response) => response,
        Err(error) => return error_result(&error.to_string()),
    };
    let mut value = match serde_json::to_value(&response.value) {
        Ok(value) => value,
        Err(error) => return error_result(&error.to_string()),
    };
    if response.value.is_none() {
        value = json!(response);
    }
    let failed = !response.is_success()
        || JobStatus::of_page(&value).is_some_and(|status| status.is_terminal() && status != JobStatus::Succeeded);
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

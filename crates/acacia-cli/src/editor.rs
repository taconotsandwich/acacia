use std::{collections::BTreeMap, path::Path};

use acacia_editor::host::{EditorHost, EditorHostRequest, EditorHostResponse, EditorHostValue};
use clap::Subcommand;
use serde_json::{json, Map, Value};

use crate::error::CliError;

#[derive(Subcommand)]
pub enum EditorAction {
    /// Print the current editor backend snapshot as JSON.
    Snapshot,

    /// Dispatch a raw editor host API request with ordinary JSON arguments.
    Dispatch {
        /// Editor API route, for example Acacia.Editor.EditorApplication.Session.
        api: String,

        /// Ordinary JSON object used as route arguments.
        #[arg(long, default_value = "{}")]
        args: String,

        /// Dispatch as a command with no expected return value.
        #[arg(long)]
        command: bool,
    },

    /// List Rust-backed headless editor host routes.
    Routes,

    /// Describe one route, or every route when no API is supplied.
    Describe {
        /// Editor API route to describe.
        api: Option<String>,
    },
}

pub fn cmd_editor(project: Option<&Path>, action: EditorAction) -> Result<(), CliError> {
    let mut host = EditorHost::new();
    if let Some(project) = project {
        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
                .with_argument("path", project.display().to_string().into()),
        );
        fail_if_error("open project", &response)?;
    }

    let response = match action {
        EditorAction::Snapshot => {
            host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"))
        }
        EditorAction::Dispatch { api, args, command } => {
            let arguments = parse_arguments(&args)?;
            let mut request = if command {
                EditorHostRequest::command(api)
            } else {
                EditorHostRequest::value(api)
            };
            request.arguments = arguments;
            host.dispatch(request)
        }
        EditorAction::Routes => {
            let routes = EditorHost::supported_routes()
                .iter()
                .map(|route| Value::String((*route).to_string()))
                .collect::<Vec<_>>();
            print_json(Value::Array(routes))?;
            return Ok(());
        }
        EditorAction::Describe { api } => {
            let request = match api {
                Some(api) => EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                    .with_argument("route", api.into()),
                None => EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoutes"),
            };
            host.dispatch(request)
        }
    };

    let output = response_to_json(response);
    let failed = output.get("error").is_some_and(|error| !error.is_null());
    print_json(output)?;
    if failed {
        return Err(CliError::Other("editor host request failed".to_string()));
    }
    Ok(())
}

fn parse_arguments(args: &str) -> Result<BTreeMap<String, EditorHostValue>, CliError> {
    let parsed = serde_json::from_str::<Value>(args)
        .map_err(|err| CliError::Other(format!("invalid editor argument JSON: {err}")))?;
    let Value::Object(fields) = parsed else {
        return Err(CliError::Other(
            "editor arguments must be a JSON object".to_string(),
        ));
    };

    Ok(fields
        .into_iter()
        .map(|(key, value)| (key, json_to_host_value(value)))
        .collect())
}

fn json_to_host_value(value: Value) -> EditorHostValue {
    match value {
        Value::Null => EditorHostValue::Null,
        Value::Bool(value) => EditorHostValue::Bool(value),
        Value::Number(value) => {
            if let Some(value) = value.as_u64() {
                EditorHostValue::U64(value)
            } else if let Some(value) = value.as_i64() {
                EditorHostValue::I64(value)
            } else {
                EditorHostValue::F64(value.as_f64().unwrap_or_default())
            }
        }
        Value::String(value) => EditorHostValue::String(value),
        Value::Array(values) => {
            EditorHostValue::List(values.into_iter().map(json_to_host_value).collect())
        }
        Value::Object(fields) => EditorHostValue::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, json_to_host_value(value)))
                .collect(),
        ),
    }
}

fn response_to_json(response: EditorHostResponse) -> Value {
    json!({
        "value": response.value.map(host_value_to_json).unwrap_or(Value::Null),
        "error": response.error.map(|error| json!({
            "kind": format!("{:?}", error.kind),
            "message": error.message,
        })),
        "message": response.message,
        "refreshHints": response.refresh_hints,
    })
}

fn host_value_to_json(value: EditorHostValue) -> Value {
    match value {
        EditorHostValue::Null => Value::Null,
        EditorHostValue::Bool(value) => Value::Bool(value),
        EditorHostValue::I64(value) => json!(value),
        EditorHostValue::U64(value) => json!(value),
        EditorHostValue::F64(value) => json!(value),
        EditorHostValue::String(value) => Value::String(value),
        EditorHostValue::List(values) => {
            Value::Array(values.into_iter().map(host_value_to_json).collect())
        }
        EditorHostValue::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, host_value_to_json(value)))
                .collect::<Map<_, _>>(),
        ),
    }
}

fn fail_if_error(action: &str, response: &EditorHostResponse) -> Result<(), CliError> {
    if let Some(error) = &response.error {
        return Err(CliError::Other(format!(
            "editor {action} failed: {}",
            error.message
        )));
    }
    Ok(())
}

fn print_json(value: Value) -> Result<(), CliError> {
    let output = serde_json::to_string_pretty(&value)
        .map_err(|err| CliError::Other(format!("failed to encode editor output: {err}")))?;
    println!("{output}");
    Ok(())
}

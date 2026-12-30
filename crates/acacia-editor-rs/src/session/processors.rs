use super::{EditorPluginSession, invoke_raw_callback};
use crate::EditorSessionError;
use acacia_script_host::editor::EditorDeclarationKind;
use serde_json::{Value, json};

impl EditorPluginSession {
    pub(super) fn build_processors(&self, arguments: &Value) -> Result<Value, EditorSessionError> {
        let stage = arguments["stage"].as_str().ok_or(EditorSessionError::MissingArgument {
            name: "build processor stage",
        })?;
        let (kind, stop) = match stage {
            "preprocess" => ("buildPreprocess", true),
            "postprocess" => ("buildPostprocess", false),
            _ => {
                return Err(EditorSessionError::InvalidArgument {
                    name: "build processor stage",
                    value: stage.to_owned(),
                });
            }
        };
        let selector = optional_selector(arguments.get("processor"), "build processor")?;
        Ok(self.processors(kind, arguments, stop, selector))
    }

    pub(super) fn asset_postprocessors(&self, arguments: &Value) -> Result<Value, EditorSessionError> {
        let (payload, selector) = match arguments {
            Value::Array(_) => (arguments, None),
            Value::Object(map) => {
                let changes = map
                    .get("changes")
                    .ok_or(EditorSessionError::MissingArgument { name: "asset changes" })?;
                if !changes.is_array() {
                    return Err(EditorSessionError::InvalidArgument {
                        name: "asset changes",
                        value: changes.to_string(),
                    });
                }
                let selector = optional_selector(map.get("processor"), "asset postprocessor")?;
                (changes, selector)
            }
            other => {
                return Err(EditorSessionError::InvalidArgument {
                    name: "asset changes",
                    value: other.to_string(),
                });
            }
        };
        Ok(self.processors("assetPostprocess", payload, false, selector))
    }

    fn processors(&self, kind: &str, arguments: &Value, stop: bool, selector: Option<&str>) -> Value {
        let plugins = self.context.plugins();
        let mut callbacks: Vec<_> = plugins.callbacks().filter(|callback|
            callback.kind == kind
                && selector.is_none_or(|target| callback.type_name == target)
                && (kind == "assetPostprocess" || plugins.declarations().any(|entry|
                    entry.plugin == callback.plugin && matches!(entry.kind, EditorDeclarationKind::BuildProcessor(processor) if processor.type_name == callback.type_name)
                ))
        ).collect();
        if let Some(target) = selector
            && callbacks.is_empty()
        {
            return json!([format!("No executable Rust {kind} handler for '{target}'")]);
        }
        callbacks.sort_by_key(|callback| (callback.order, callback.plugin, callback.type_name, callback.method));
        let arguments = arguments.to_string();
        let mut failures = Vec::new();
        for callback in callbacks {
            if let Err(error) = invoke_raw_callback(callback.invoke, &arguments) {
                failures.push(format!("Rust editor {kind} '{}' failed: {error}", callback.type_name));
                if stop {
                    break;
                }
            }
        }
        json!(failures)
    }
}

fn optional_selector<'a>(value: Option<&'a Value>, name: &'static str) -> Result<Option<&'a str>, EditorSessionError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(target)) => Ok(Some(target.as_str())),
        Some(other) => Err(EditorSessionError::InvalidArgument {
            name,
            value: other.to_string(),
        }),
    }
}

use super::{EditorPluginSession, invoke_raw_callback};
use crate::EditorSessionError;
use acacia_script_host::editor::EditorDeclarationKind;
use serde_json::{Value, json};

impl EditorPluginSession {
    pub(super) fn build_processors(&self, arguments: &Value) -> Result<Value, EditorSessionError> {
        let stage = arguments["stage"].as_str().ok_or(EditorSessionError::MissingArgument {
            name: "build processor stage",
        })?;
        let kind = match stage {
            "preprocess" => "buildPreprocess",
            "postprocess" => "buildPostprocess",
            _ => {
                return Err(EditorSessionError::InvalidArgument {
                    name: "build processor stage",
                    value: stage.to_owned(),
                });
            }
        };
        let selector = required_selector(arguments.get("processor"), "build processor")?;
        Ok(self.run_processor(kind, arguments, selector))
    }

    pub(super) fn asset_postprocessors(&self, arguments: &Value) -> Result<Value, EditorSessionError> {
        let Some(map) = arguments.as_object() else {
            return Err(EditorSessionError::InvalidArgument {
                name: "asset changes",
                value: arguments.to_string(),
            });
        };
        let changes = map
            .get("changes")
            .ok_or(EditorSessionError::MissingArgument { name: "asset changes" })?;
        if !changes.is_array() {
            return Err(EditorSessionError::InvalidArgument {
                name: "asset changes",
                value: changes.to_string(),
            });
        }
        let selector = required_selector(map.get("processor"), "asset postprocessor")?;
        Ok(self.run_processor("assetPostprocess", changes, selector))
    }

    fn run_processor(&self, kind: &str, arguments: &Value, target: &str) -> Value {
        let plugins = self.context.plugins();
        let mut callbacks: Vec<_> = plugins
            .callbacks()
            .filter(|callback| {
                callback.kind == kind
                    && callback.type_name == target
                    && (kind == "assetPostprocess"
                        || plugins.declarations().any(|entry| {
                            entry.plugin == callback.plugin
                                && matches!(
                                    entry.kind,
                                    EditorDeclarationKind::BuildProcessor(processor)
                                        if processor.type_name == callback.type_name
                                )
                        }))
            })
            .collect();
        if callbacks.is_empty() {
            return json!([format!("No executable Rust {kind} handler for '{target}'")]);
        }
        callbacks.sort_by_key(|callback| (callback.order, callback.plugin, callback.type_name, callback.method));
        let arguments = arguments.to_string();
        let mut failures = Vec::new();
        for callback in callbacks {
            if let Err(error) = invoke_raw_callback(callback.invoke, &arguments) {
                failures.push(format!("Rust editor {kind} '{}' failed: {error}", callback.type_name));
            }
        }
        json!(failures)
    }
}

fn required_selector<'a>(value: Option<&'a Value>, name: &'static str) -> Result<&'a str, EditorSessionError> {
    match value {
        None | Some(Value::Null) => Err(EditorSessionError::MissingArgument { name }),
        Some(Value::String(target)) if !target.trim().is_empty() => Ok(target.as_str()),
        Some(other) => Err(EditorSessionError::InvalidArgument {
            name,
            value: other.to_string(),
        }),
    }
}

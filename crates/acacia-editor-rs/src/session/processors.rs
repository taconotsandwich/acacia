use super::{EditorPluginSession, catch_callback};
use crate::EditorSessionError;
use acacia_script_rs::editor::EditorDeclarationKind;
use serde_json::{Value, json};

impl EditorPluginSession {
    pub(super) fn build_processors(&self, arguments: &Value) -> Result<Value, EditorSessionError> {
        let stage = arguments["stage"]
            .as_str()
            .ok_or(EditorSessionError::MissingArgument {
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
        Ok(self.processors(kind, arguments, stop))
    }

    pub(super) fn asset_postprocessors(&self, arguments: &Value) -> Value {
        self.processors("assetPostprocess", arguments, false)
    }

    fn processors(&self, kind: &str, arguments: &Value, stop: bool) -> Value {
        let plugins = self.context.plugins();
        let mut callbacks: Vec<_> = plugins.callbacks().filter(|callback|
            callback.kind == kind && (kind == "assetPostprocess" || plugins.declarations().any(|entry|
                entry.plugin == callback.plugin && matches!(entry.kind, EditorDeclarationKind::BuildProcessor(processor) if processor.type_name == callback.type_name)
            ))
        ).collect();
        callbacks.sort_by_key(|callback| (callback.order, callback.plugin, callback.type_name, callback.method));
        let arguments = arguments.to_string();
        let mut failures = Vec::new();
        for callback in callbacks {
            if let Err(error) = catch_callback(|| (callback.invoke)(&arguments)) {
                failures.push(format!("Rust editor {kind} '{}' failed: {error}", callback.type_name));
                if stop {
                    break;
                }
            }
        }
        json!(failures)
    }
}

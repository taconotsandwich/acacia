use super::{catch_callback, EditorPluginSession};
use acacia_script_rs::editor::{EditorDeclarationKind, EDITOR_CALLBACKS, EDITOR_DECLARATIONS};
use serde_json::{json, Value};

impl EditorPluginSession {
    pub(super) fn build_processors(&self, arguments: &Value) -> Result<Value, String> {
        let (kind, stop) = match arguments["stage"].as_str() {
            Some("preprocess") => ("buildPreprocess", true),
            Some("postprocess") => ("buildPostprocess", false),
            _ => return Err("Unknown build processor stage".into()),
        };
        Ok(self.processors(kind, arguments, stop))
    }

    pub(super) fn asset_postprocessors(&self, arguments: &Value) -> Value {
        self.processors("assetPostprocess", arguments, false)
    }

    fn processors(&self, kind: &str, arguments: &Value, stop: bool) -> Value {
        let mut callbacks: Vec<_> = EDITOR_CALLBACKS.iter().filter(|callback|
            callback.kind == kind && (kind == "assetPostprocess" || EDITOR_DECLARATIONS.iter().any(|entry|
                entry.plugin == callback.plugin && matches!(entry.kind, EditorDeclarationKind::BuildProcessor(processor) if processor.type_name == callback.type_name)
            ))
        ).collect();
        callbacks.sort_by_key(|callback| {
            (
                callback.order,
                callback.plugin,
                callback.type_name,
                callback.method,
            )
        });
        let arguments = arguments.to_string();
        let mut failures = Vec::new();
        for callback in callbacks {
            if let Err(error) = catch_callback(|| (callback.invoke)(&arguments)) {
                failures.push(format!(
                    "Rust editor {kind} '{}' failed: {error}",
                    callback.type_name
                ));
                if stop {
                    break;
                }
            }
        }
        json!(failures)
    }
}

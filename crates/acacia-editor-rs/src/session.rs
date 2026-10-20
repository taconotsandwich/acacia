use std::{cell::Cell, rc::Rc};

use acacia_script_rs::editor::{EditorDeclarationKind, EDITOR_CALLBACKS, EDITOR_DECLARATIONS};
use serde_json::Value;

use crate::{EditorContext, EditorEvent, EditorEventKind};

pub(crate) mod commands;
mod processors;
mod tools;

pub struct EditorPluginSession {
    context: EditorContext,
    active: Cell<bool>,
    stopping: Cell<bool>,
    tools: tools::Tools,
}

impl EditorPluginSession {
    pub fn new(host: impl Fn(&str, Value) -> Result<Value, String> + 'static) -> Self {
        Self {
            context: EditorContext::new(Rc::new(host)),
            active: Cell::new(true),
            stopping: Cell::new(false),
            tools: tools::Tools::default(),
        }
    }

    pub fn run_hooks(&self, kind: &str) -> Vec<String> {
        if !self.active.get() {
            return vec!["The Rust editor session has unloaded".into()];
        }
        self.context.with(|| {
            let mut hooks: Vec<_> = EDITOR_DECLARATIONS
                .iter()
                .filter_map(|entry| match entry.kind {
                    EditorDeclarationKind::Hook(hook) if hook.kind == kind => {
                        Some((entry.plugin, hook))
                    }
                    _ => None,
                })
                .collect();
            hooks.sort_by_key(|(plugin, hook)| (hook.order, *plugin, hook.type_name, hook.method));
            hooks
                .into_iter()
                .filter_map(|(_, hook)| {
                    self.invoke(hook.kind, hook.type_name, hook.method, "")
                        .err()
                        .map(|error| {
                            format!(
                                "Rust editor {} hook '{}::{}' failed: {error}",
                                kind, hook.type_name, hook.method
                            )
                        })
                })
                .collect()
        })
    }

    pub(crate) fn invoke(
        &self,
        kind: &str,
        type_name: &str,
        method: &str,
        arguments: &str,
    ) -> Result<String, String> {
        if !self.active.get() {
            return Err("The Rust editor session has unloaded".into());
        }
        invoke_callback(kind, type_name, method, arguments)
    }

    pub fn shutdown(&self) -> Vec<String> {
        if !self.active.get() || self.stopping.replace(true) {
            return Vec::new();
        }
        let mut failures = self.run_hooks("codeDeinitializing");
        failures.extend(self.context.with(|| self.tools.disable()));
        failures.extend(self.run_hooks("codeUnloading"));
        failures.extend(self.context.events.clear());
        self.active.set(false);
        failures
    }

    pub fn call(&self, operation: &str, arguments: &Value) -> Result<Value, String> {
        if !self.active.get() || self.stopping.get() {
            return Err("The Rust editor session has unloaded".into());
        }
        self.context.with(|| match operation {
            "gizmos" => crate::gizmos::draw_batch(arguments),
            "hooks" => Ok(serde_json::json!(
                self.run_hooks(arguments.as_str().ok_or("Missing hook kind")?)
            )),
            "event" => {
                let kind = match arguments["kind"].as_str() {
                    Some("playModeChanged") => EditorEventKind::PlayModeChanged,
                    Some("selectionChanged") => EditorEventKind::SelectionChanged,
                    Some("worldChanged") => EditorEventKind::WorldChanged,
                    Some("undoChanged") => EditorEventKind::UndoChanged,
                    Some("buildStarted") => EditorEventKind::BuildStarted,
                    Some("buildFinished") => EditorEventKind::BuildFinished,
                    Some("assetsChanged") => EditorEventKind::AssetsChanged,
                    _ => return Err("Unknown editor event kind".into()),
                };
                Ok(serde_json::json!(self.context.events.raise(&EditorEvent {
                    kind,
                    data: arguments.clone()
                })))
            }
            "hasCommand" => Ok(serde_json::json!(
                self.has_command(arguments.as_str().ok_or("Missing command id")?)
            )),
            "command" => commands::execute(arguments),
            "disabledCommands" => Ok(self.disabled_commands()),
            "hasTool" => Ok(serde_json::json!(self
                .tools
                .contains(arguments.as_str().ok_or("Missing tool id")?))),
            "toolAvailable" => Ok(serde_json::json!(self
                .tools
                .available(arguments.as_str().ok_or("Missing tool id")?)?)),
            "activateTool" => Ok(serde_json::json!(self
                .tools
                .activate(arguments.as_str().ok_or("Missing tool id")?)?)),
            "toolPointer" => self.tools.pointer(arguments),
            "toolKey" => self.tools.key(arguments),
            "drawTool" => self.tools.draw(),
            "buildProcessors" => self.build_processors(arguments),
            "assetPostprocessors" => Ok(self.asset_postprocessors(arguments)),
            _ => Err(format!("Unknown Rust editor operation '{operation}'")),
        })
    }

    pub(crate) fn enable_tools(&self) -> Vec<String> {
        if !self.active.get() || self.stopping.get() {
            return vec!["The Rust editor session has unloaded".into()];
        }
        self.context.with(|| self.tools.enable())
    }
}

fn invoke_callback(
    kind: &str,
    type_name: &str,
    method: &str,
    arguments: &str,
) -> Result<String, String> {
    let mut callbacks = EDITOR_CALLBACKS.iter().filter(|callback| {
        callback.kind == kind && callback.type_name == type_name && callback.method == method
    });
    let callback = callbacks
        .next()
        .ok_or_else(|| format!("No executable Rust {kind} handler for '{type_name}::{method}'"))?;
    if callbacks.next().is_some() {
        return Err(format!(
            "More than one Rust {kind} handler for '{type_name}::{method}'"
        ));
    }
    catch_callback(|| (callback.invoke)(arguments))
}

pub(crate) fn catch_callback<T>(callback: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback)).map_err(|panic| {
        panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
            .unwrap_or_else(|| "The callback panicked".to_owned())
    })?
}

impl Drop for EditorPluginSession {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

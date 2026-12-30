use std::{cell::RefCell, rc::Rc};

use acacia_script_host::editor::EditorDeclarationKind;
use serde_json::{Value, json};

use super::{catch_callback, catch_panic};
use crate::{
    EditorSessionError, EditorTool, ToolDrawContext, ToolHandleEvent, ToolKeyEvent, ToolPointerEvent, ToolResponse,
    plugins::PluginScope, tool::EDITOR_TOOL_FACTORIES,
};

#[derive(Clone)]
struct Entry {
    id: &'static str,
    tool: Rc<RefCell<Box<dyn EditorTool>>>,
}

#[derive(Default)]
struct State {
    enabled: bool,
    entries: Vec<Entry>,
    active: Option<Entry>,
}

#[derive(Default)]
pub(super) struct Tools(RefCell<State>);

fn call<T>(
    entry: &Entry,
    callback: impl FnOnce(&mut dyn EditorTool) -> Result<T, Box<dyn std::error::Error + Send + Sync>>,
) -> Result<T, EditorSessionError> {
    catch_panic(
        || {
            let mut tool = entry
                .tool
                .try_borrow_mut()
                .map_err(|_| EditorSessionError::CallbackReentered {
                    kind: "editor tool",
                    id: entry.id.to_owned(),
                })?;
            callback(tool.as_mut()).map_err(EditorSessionError::Callback)
        },
        EditorSessionError::CallbackPanicked,
    )
}

impl Tools {
    pub(super) fn enable(&self, plugins: &PluginScope) -> Vec<String> {
        if std::mem::replace(&mut self.0.borrow_mut().enabled, true) {
            return Vec::new();
        }
        let mut factories: Vec<_> = EDITOR_TOOL_FACTORIES
            .iter()
            .filter(|factory| plugins.admits(factory.plugin))
            .collect();
        factories.sort_by_key(|factory| (factory.plugin, factory.type_name, factory.id));
        let mut failures = Vec::new();
        for factory in factories {
            if !self.0.borrow().enabled {
                break;
            }
            let declared = plugins
                .declarations()
                .filter(|entry| {
                    entry.plugin == factory.plugin
                        && matches!(entry.kind, EditorDeclarationKind::Tool(tool) if tool.id == factory.id)
                })
                .count()
                == 1;
            if !declared || self.contains(factory.id) {
                failures.push(format!(
                    "Editor tool '{}' needs exactly one declaration and factory",
                    factory.id
                ));
                continue;
            }
            let created = catch_panic(
                || {
                    let mut tool = (factory.create)();
                    tool.on_enable().map_err(EditorSessionError::Callback)?;
                    Ok(Entry {
                        id: factory.id,
                        tool: Rc::new(RefCell::new(tool)),
                    })
                },
                EditorSessionError::CallbackPanicked,
            );
            match created {
                Ok(entry) if self.0.borrow().enabled => self.0.borrow_mut().entries.push(entry),
                Ok(entry) => {
                    if let Err(error) = call(&entry, |tool| tool.on_disable()) {
                        failures.push(format!("Editor tool '{}' failed to disable: {error}", entry.id));
                    }
                    break;
                }
                Err(error) => failures.push(format!("Editor tool '{}' failed to enable: {error}", factory.id)),
            }
        }
        failures
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.0.borrow().entries.iter().any(|entry| entry.id == id)
    }

    pub(super) fn available(&self, id: &str) -> Result<bool, EditorSessionError> {
        call(&self.entry(id)?, |tool| tool.is_available())
    }

    fn entry(&self, id: &str) -> Result<Entry, EditorSessionError> {
        self.0
            .borrow()
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
            .ok_or_else(|| EditorSessionError::ToolNotEnabled { id: id.to_owned() })
    }

    pub(super) fn activate(&self, id: &str) -> Result<bool, EditorSessionError> {
        let previous = self.0.borrow_mut().active.take();
        if let Some(previous) = previous {
            call(&previous, |tool| tool.on_will_be_deactivated())?;
        }
        if id.is_empty() {
            return Ok(true);
        }
        let entry = self.entry(id)?;
        if !call(&entry, |tool| tool.is_available())? {
            return Ok(false);
        }
        if !self.0.borrow().enabled {
            return Err(EditorSessionError::ToolsUnloaded);
        }
        self.0.borrow_mut().active = Some(entry.clone());
        if let Err(error) = call(&entry, |tool| tool.on_activated()) {
            self.clear_if_active(&entry);
            return Err(error);
        }
        Ok(self.is_active(&entry))
    }

    fn active(&self) -> Option<Entry> {
        self.0.borrow().active.clone()
    }

    fn is_active(&self, entry: &Entry) -> bool {
        self.0
            .borrow()
            .active
            .as_ref()
            .is_some_and(|active| Rc::ptr_eq(&active.tool, &entry.tool))
    }

    fn clear_if_active(&self, entry: &Entry) {
        if self.is_active(entry) {
            self.0.borrow_mut().active = None;
        }
    }

    pub(super) fn pointer(&self, arguments: &Value) -> Result<Value, EditorSessionError> {
        let Some(entry) = self.active() else {
            return Ok(json!(ToolResponse::Ignored));
        };
        let event: ToolPointerEvent =
            serde_json::from_value(arguments.clone()).map_err(EditorSessionError::DecodeArguments)?;
        let response = call(&entry, |tool| tool.on_pointer(&event))?;
        Ok(json!(if self.is_active(&entry) {
            response
        } else {
            ToolResponse::Ignored
        }))
    }

    pub(super) fn key(&self, arguments: &Value) -> Result<Value, EditorSessionError> {
        let Some(entry) = self.active() else {
            return Ok(json!(ToolResponse::Ignored));
        };
        let Ok(key) = serde_json::from_value(arguments["key"].clone()) else {
            return Ok(json!(ToolResponse::Ignored));
        };
        let event = ToolKeyEvent {
            key,
            pressed: arguments["pressed"]
                .as_bool()
                .ok_or(EditorSessionError::MissingArgument { name: "tool key state" })?,
            modifiers: serde_json::from_value(arguments["modifiers"].clone())
                .map_err(EditorSessionError::DecodeArguments)?,
        };
        let response = call(&entry, |tool| tool.on_key(&event))?;
        Ok(json!(if self.is_active(&entry) {
            response
        } else {
            ToolResponse::Ignored
        }))
    }

    pub(super) fn handle(&self, arguments: &Value) -> Result<Value, EditorSessionError> {
        let Some(entry) = self.active() else {
            return Ok(Value::Null);
        };
        let event: ToolHandleEvent =
            serde_json::from_value(arguments.clone()).map_err(EditorSessionError::DecodeArguments)?;
        call(&entry, |tool| tool.on_handle(&event))?;
        Ok(Value::Null)
    }

    pub(super) fn draw(&self, view: &Value) -> Result<Value, EditorSessionError> {
        let Some(entry) = self.active() else {
            return Ok(json!({"shapes": [], "handles": []}));
        };
        let mut drawing = ToolDrawContext::new(view).map_err(EditorSessionError::DecodeArguments)?;
        call(&entry, |tool| tool.on_draw(&mut drawing))?;
        Ok(if self.is_active(&entry) {
            drawing.finish()
        } else {
            json!({"shapes": [], "handles": []})
        })
    }

    pub(super) fn disable(&self) -> Vec<String> {
        let (active, entries) = {
            let mut state = self.0.borrow_mut();
            state.enabled = false;
            (state.active.take(), std::mem::take(&mut state.entries))
        };
        let mut failures = Vec::new();
        if let Some(active) = active
            && let Err(error) = call(&active, |tool| tool.on_will_be_deactivated())
        {
            failures.push(format!("Editor tool '{}' failed to deactivate: {error}", active.id));
        }
        for entry in entries {
            if let Err(error) = call(&entry, |tool| tool.on_disable()) {
                failures.push(format!("Editor tool '{}' failed to disable: {error}", entry.id));
            }
            if let Err(error) = catch_callback(|| drop(entry)) {
                failures.push(format!("Dropping an editor tool failed: {error}"));
            }
        }
        failures
    }
}

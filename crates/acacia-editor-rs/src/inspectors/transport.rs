use super::*;
use crate::{
    EditorSessionError,
    native::{GuiTarget, HostRequest, PresentationOperation},
    session::catch_panic,
};
use std::collections::BTreeMap;

impl Inspectors {
    pub fn call(&self, operation: &str, arguments: &Value) -> Result<Value, EditorSessionError> {
        match operation {
            "componentHook" => {
                let key = arguments["componentType"]
                    .as_str()
                    .ok_or(EditorSessionError::MissingArgument { name: "component type" })?;
                let code = self.component(key)?;
                catch_panic(|| code.run(arguments), EditorSessionError::CallbackPanicked)
            }
            "inspectorShow" => {
                self.show(serde_json::from_value(arguments.clone()).map_err(EditorSessionError::DecodeArguments)?)
            }
            "inspectorFailures" => Ok(json!(std::mem::take(&mut *self.failures.borrow_mut()))),
            "inspectorOwns" => {
                let target: GuiTarget =
                    serde_json::from_value(arguments["owner"].clone()).map_err(EditorSessionError::DecodeArguments)?;
                let GuiTarget::Inspector { section } = target else {
                    return Ok(json!(false));
                };
                Ok(json!(self.shown.borrow().get(&section).is_some_and(
                    |entry| entry.surface.active.get()
                        && Some(entry.surface.instance) == arguments["instance"].as_u64()
                        && entry.gui.canvas.get() != 0
                        && Some(entry.gui.canvas.get()) == arguments["canvas"].as_u64()
                )))
            }
            "inspectorPresent" => {
                let canvases: BTreeMap<String, u64> =
                    serde_json::from_value(arguments.clone()).map_err(EditorSessionError::DecodeArguments)?;
                for (id, canvas) in canvases {
                    let entry = self.shown.borrow().get(&id).cloned();
                    if let Some(entry) = entry {
                        let failures = self.present(&entry, canvas);
                        self.failures.borrow_mut().extend(failures);
                    }
                }
                Ok(Value::Null)
            }
            _ => Err(EditorSessionError::UnknownOperation {
                operation: operation.to_owned(),
            }),
        }
    }
    fn present(&self, entry: &registry::Entry, canvas: u64) -> Vec<String> {
        if canvas == 0 {
            return vec!["The inspector canvas is not mounted".into()];
        }
        let mounted = entry.gui.canvas.replace(canvas) != canvas;
        let mut failures = Vec::new();
        if mounted {
            let result = (|| {
                let mut code = entry
                    .code
                    .try_borrow_mut()
                    .map_err(|_| EditorSessionError::CallbackReentered {
                        kind: "inspector mount",
                        id: entry.section.id.clone(),
                    })?;
                if let Some(code) = code.as_mut() {
                    catch_panic(|| code.mounted(), EditorSessionError::CallbackPanicked)?;
                }
                Ok::<(), EditorSessionError>(())
            })();
            if let Err(error) = result {
                failures.push(error.to_string());
            }
        }
        failures.extend(crate::gui::take_events(
            canvas,
            || {
                let value = self.context.transport(HostRequest::Presentation {
                    owner: entry.surface.target.clone(),
                    instance: entry.surface.instance,
                    canvas,
                    operation: PresentationOperation::TakeEvents,
                })?;
                Ok(serde_json::from_value(value)?)
            },
            || entry.surface.active.get() && entry.gui.canvas.get() == canvas,
            |event| {
                let mut code = entry
                    .code
                    .try_borrow_mut()
                    .map_err(|_| EditorSessionError::CallbackReentered {
                        kind: "inspector action",
                        id: entry.section.id.clone(),
                    })?;
                if let Some(code) = code.as_mut() {
                    catch_panic(|| code.action(event), EditorSessionError::CallbackPanicked)?;
                }
                Ok(())
            },
        ));
        failures
    }
}

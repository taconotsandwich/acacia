use super::*;
use crate::{
    native::{GuiTarget, HostRequest, PresentationOperation},
    session::catch_callback,
};
use std::collections::BTreeMap;

impl Inspectors {
    pub fn call(&self, operation: &str, arguments: &Value) -> Result<Value, String> {
        match operation {
            "componentHook" => {
                let key = arguments["componentType"]
                    .as_str()
                    .ok_or("Missing component type")?;
                let code = self.component(key)?;
                catch_callback(|| code.run(arguments))
            }
            "inspectorShow" => self.show(
                serde_json::from_value(arguments.clone()).map_err(|error| error.to_string())?,
            ),
            "inspectorFailures" => Ok(json!(std::mem::take(&mut *self.failures.borrow_mut()))),
            "inspectorOwns" => {
                let target: GuiTarget = serde_json::from_value(arguments["owner"].clone())
                    .map_err(|error| error.to_string())?;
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
                    serde_json::from_value(arguments.clone()).map_err(|error| error.to_string())?;
                for (id, canvas) in canvases {
                    let entry = self.shown.borrow().get(&id).cloned();
                    if let Some(entry) = entry {
                        let error = self.present(&entry, canvas).err();
                        self.failures.borrow_mut().extend(error);
                    }
                }
                Ok(Value::Null)
            }
            _ => Err(format!("Unknown Rust inspector operation '{operation}'")),
        }
    }
    fn present(&self, entry: &registry::Entry, canvas: u64) -> Result<(), String> {
        if canvas == 0 {
            return Err("The inspector canvas is not mounted".into());
        }
        if entry.gui.canvas.replace(canvas) != canvas {
            entry.gui.cursor.set(0);
        }
        let bytes: Vec<u8> =
            serde_json::from_value(self.context.transport(HostRequest::Presentation {
                owner: entry.surface.target.clone(),
                instance: entry.surface.instance,
                canvas,
                operation: PresentationOperation::ReadActions {
                    cursor: entry.gui.cursor.get(),
                },
            })?)
            .map_err(|error| error.to_string())?;
        let (cursor, actions) = crate::gui::actions(&bytes)?;
        entry.gui.cursor.set(cursor);
        for action in actions {
            if !entry.surface.active.get() || entry.gui.canvas.get() != canvas {
                break;
            }
            let mut code = entry
                .code
                .try_borrow_mut()
                .map_err(|_| "The inspector action is already running")?;
            if let Some(code) = code.as_mut() {
                catch_callback(|| code.action(action))?;
            }
        }
        Ok(())
    }
}

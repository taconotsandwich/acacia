use super::*;
use crate::{
    EditorSessionError,
    native::{GuiTarget, HostRequest, PresentationOperation},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

impl Panels {
    pub fn call(&self, operation: &str, arguments: &Value) -> Result<Value, EditorSessionError> {
        match operation {
            "overlayOpen" => self
                .change(|| {
                    self.open(
                        arguments
                            .as_str()
                            .ok_or(EditorSessionError::MissingArgument { name: "viewport id" })?,
                    )
                })
                .map(|()| Value::Null),
            "overlayClose" => self
                .change(|| {
                    self.close(
                        arguments
                            .as_str()
                            .ok_or(EditorSessionError::MissingArgument { name: "viewport id" })?,
                    )
                })
                .map(|()| Value::Null),
            "overlaySnapshot" => {
                let panels: Vec<_> = self.viewports.borrow().values().flatten().cloned().collect();
                Ok(json!(
                    panels
                        .iter()
                        .map(|panel| {
                            let mut state = panel.snapshot();
                            if let GuiTarget::Overlay { viewport, id } = &panel.surface.target {
                                state["viewport"] = json!(viewport);
                                state["id"] = json!(id);
                            }
                            state["visible"] = json!(panel.invoke(|code| Ok(code.visible())).unwrap_or_else(|error| {
                                self.failures.borrow_mut().push(error);
                                false
                            }));
                            state
                        })
                        .collect::<Vec<_>>()
                ))
            }
            "overlayRegistered" => serde_json::to_value(self.registered()).map_err(EditorSessionError::EncodeResponse),
            "settingsShow" => self.change(|| self.show(arguments.as_str())).map(|()| Value::Null),
            "settingsSnapshot" => Ok(self.shown.borrow().as_ref().map_or(Value::Null, |panel| {
                let mut state = panel.snapshot();
                if let GuiTarget::SettingsPage { path } = &panel.surface.target {
                    state["path"] = json!(path);
                }
                state
            })),
            "panelFailures" => Ok(json!(std::mem::take(&mut *self.failures.borrow_mut()))),
            "guiOwns" => {
                let target: GuiTarget =
                    serde_json::from_value(arguments["owner"].clone()).map_err(EditorSessionError::DecodeArguments)?;
                Ok(json!(self.all().iter().any(|panel| panel.surface.target == target
                    && panel.surface.active.get()
                    && Some(panel.surface.instance) == arguments["instance"].as_u64()
                    && panel.gui.canvas.get() != 0
                    && Some(panel.gui.canvas.get()) == arguments["canvas"].as_u64())))
            }
            "overlayPresent" => {
                let canvases: BTreeMap<String, BTreeMap<String, u64>> =
                    serde_json::from_value(arguments.clone()).map_err(EditorSessionError::DecodeArguments)?;
                for panel in self.all() {
                    if let GuiTarget::Overlay { viewport, id } = &panel.surface.target
                        && let Some(canvas) = canvases.get(viewport).and_then(|entries| entries.get(id))
                    {
                        self.present(&panel, *canvas);
                    }
                }
                Ok(Value::Null)
            }
            "settingsPresent" => {
                let shown = self.shown.borrow().clone();
                if let Some(panel) =
                    shown.filter(|panel| Some(panel.surface.instance) == arguments["instance"].as_u64())
                {
                    self.present(
                        &panel,
                        arguments["canvas"]
                            .as_u64()
                            .ok_or(EditorSessionError::MissingArgument {
                                name: "settings canvas",
                            })?,
                    );
                }
                Ok(Value::Null)
            }
            _ => Err(EditorSessionError::UnknownOperation {
                operation: operation.to_owned(),
            }),
        }
    }
    fn all(&self) -> Vec<Rc<LivePanel>> {
        self.viewports
            .borrow()
            .values()
            .flatten()
            .cloned()
            .chain(self.shown.borrow().iter().cloned())
            .collect()
    }
    fn present(&self, panel: &Rc<LivePanel>, canvas: u64) {
        if canvas == 0 {
            self.failures
                .borrow_mut()
                .push("The editor panel canvas is not mounted".into());
            return;
        }
        if panel.gui.canvas.replace(canvas) != canvas {
            panel.gui.cursor.set(None);
        }
        let failures = crate::gui::read_actions(
            &panel.gui,
            |cursor| {
                let value = self
                    .context
                    .transport(HostRequest::Presentation {
                        owner: panel.surface.target.clone(),
                        instance: panel.surface.instance,
                        canvas,
                        operation: PresentationOperation::ReadActions { cursor },
                    })
                    .map_err(|error| error.to_string())?;
                serde_json::from_value(value).map_err(|error| error.to_string())
            },
            || panel.surface.active.get() && panel.gui.canvas.get() == canvas,
            |action| panel.invoke(|code| code.action(action)),
        );
        self.failures.borrow_mut().extend(failures);
    }
}

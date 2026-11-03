use super::*;
pub(super) use crate::native::SavedWindow;

impl Windows {
    pub(crate) fn call(&self, operation: &str, arguments: &Value) -> Result<Value, String> {
        self.ensure_running()?;
        let id = || {
            arguments
                .as_str()
                .ok_or_else(|| "Missing window id".to_owned())
        };
        match operation {
            "windowStage" => {
                self.initializing.set(true);
                self.restoration_ready.set(false);
                self.closed_initializing.borrow_mut().clear();
                if !arguments.is_null() {
                    *self.deferred.borrow_mut() =
                        serde_json::from_value(arguments["windows"].clone())
                            .map_err(|error| error.to_string())?;
                }
                Ok(Value::Null)
            }
            "windowSnapshot" => {
                self.flush();
                let mut open = serde_json::Map::new();
                let mut close_prompts = vec![];
                for entry in self.entries() {
                    open.insert(entry.handle.id().into(), json!({"declarationId": entry.declaration, "instance": entry.handle.instance(), "document": *entry.gui.document.borrow(), "repaints": entry.handle.0.repaints.get()}));
                    if let Some(prompt) = entry.pending_close.borrow().clone() {
                        close_prompts.push(prompt);
                    }
                }
                close_prompts.sort_by_key(|prompt| prompt["request"].as_u64());
                Ok(
                    json!({"registered": self.registered(), "open": open, "closePrompts": close_prompts, "failures": std::mem::take(&mut *self.failures.borrow_mut())}),
                )
            }
            "windowOpen" => {
                self.open(id()?, false)?;
                Ok(Value::Null)
            }
            "windowClose" => {
                if let Some(entry) = self.get(id()?) {
                    entry.handle.close()?;
                }
                Ok(Value::Null)
            }
            "windowRetire" => {
                if let Some(entry) = self.get(id()?) {
                    self.close_open(&entry, false);
                }
                Ok(Value::Null)
            }
            "windowCompleteClose" => {
                self.complete_close(arguments)?;
                Ok(Value::Null)
            }
            "windowAssetOpened" => {
                let window = arguments["id"].as_str().ok_or("Missing window id")?;
                let asset = arguments["asset"].as_str().ok_or("Missing asset id")?;
                let path = arguments["path"].as_str().ok_or("Missing asset path")?;
                let entry = self
                    .get(window)
                    .ok_or_else(|| format!("Editor window '{window}' is not open"))?;
                self.with_code(&entry, |code| code.asset_opened(asset, path))?;
                Ok(Value::Null)
            }
            "windowVisibility" => {
                let ids = serde_json::from_value::<Vec<String>>(arguments.clone())
                    .map_err(|error| error.to_string())?;
                self.visibility(&ids);
                Ok(Value::Null)
            }
            "windowFocus" => {
                self.focus(
                    arguments["previous"].as_str(),
                    arguments["current"].as_str(),
                );
                Ok(Value::Null)
            }
            "windowUpdate" => self
                .update(arguments.as_f64().ok_or("Missing window update time")?)
                .map(|value| json!(value)),
            "windowPresent" => {
                self.present(arguments)?;
                Ok(Value::Null)
            }
            "windowOwns" => Ok(json!(
                arguments["id"]
                    .as_str()
                    .and_then(|id| self.get(id))
                    .is_some_and(|entry| arguments["instance"].as_u64()
                        == Some(entry.handle.instance())
                        && arguments["canvas"].as_u64() == Some(entry.gui.canvas.get())
                        && entry.gui.canvas.get() != 0)
            )),
            "windowCapture" => self.capture(),
            "windowRestore" => {
                self.restoration_ready.set(true);
                self.restore(arguments)?;
                Ok(json!(std::mem::take(&mut *self.failures.borrow_mut())))
            }
            "windowResume" => {
                self.restoration_ready.set(true);
                self.restore_registered();
                self.deferred.borrow_mut().clear();
                let pending = std::mem::take(&mut *self.pending.borrow_mut());
                for (id, entry) in pending {
                    if self.get(&id).is_none()
                        && self.find(&entry.declaration).is_none_or(|_| {
                            self.registrations.borrow()[&entry.declaration]
                                .descriptor
                                .instances
                                == EditorWindowInstances::Multiple
                        })
                        && let Err(error) = self.show(entry)
                    {
                        self.failures.borrow_mut().push(error);
                    }
                }
                if self.initializing.replace(false) {
                    self.closed_initializing.borrow_mut().clear();
                    let mut entries = self.entries();
                    entries.sort_by_key(|entry| entry.handle.instance());
                    for entry in entries {
                        if let Err(error) = self.enable(&entry) {
                            self.failures.borrow_mut().push(error);
                        }
                    }
                }
                Ok(json!(std::mem::take(&mut *self.failures.borrow_mut())))
            }
            _ => Err(format!("Unknown Rust window operation '{operation}'")),
        }
    }

    fn present(&self, arguments: &Value) -> Result<(), String> {
        let canvases: std::collections::BTreeMap<String, u64> =
            serde_json::from_value(arguments.clone()).map_err(|error| error.to_string())?;
        for (id, canvas) in canvases {
            let Some(entry) = self.get(&id) else {
                continue;
            };
            let result: Result<(), String> = (|| {
                if entry.gui.canvas.replace(canvas) != canvas {
                    entry.gui.cursor.set(0);
                }
                if canvas == 0 {
                    return Err("The editor UI canvas is not mounted".into());
                }
                let bytes: Vec<u8> = serde_json::from_value(self.context.transport(
                    crate::native::HostRequest::Presentation {
                        owner: crate::native::GuiTarget::Window { id: id.clone() },
                        instance: entry.handle.instance(),
                        canvas,
                        operation: crate::native::PresentationOperation::ReadActions {
                            cursor: entry.gui.cursor.get(),
                        },
                    },
                )?)
                .map_err(|error| error.to_string())?;
                let (cursor, actions) = crate::gui::actions(&bytes)?;
                entry.gui.cursor.set(cursor);
                for action in actions {
                    if !self.current(&entry) || entry.gui.canvas.get() != canvas {
                        break;
                    }
                    self.with_code(&entry, |code| code.action(action))?;
                }
                Ok(())
            })();
            self.record(&entry, result);
        }
        Ok(())
    }

    fn capture(&self) -> Result<Value, String> {
        let mut windows = vec![];
        for entry in self.entries() {
            let fields = self.with_code(&entry, |code| code.capture())?;
            let properties = entry.handle.properties()?;
            if !properties.min_size.iter().all(|value| value.is_finite())
                || properties.max_size.iter().any(|value| value.is_nan())
            {
                return Err("Window sizes cannot be captured because they are invalid".into());
            }
            let saved = SavedWindow {
                id: entry.handle.id().into(),
                declaration_id: entry.declaration.clone(),
                fields,
                title: properties.title.clone(),
                min_size: properties.min_size,
                max_size: properties
                    .max_size
                    .map(|value| if value.is_finite() { Some(value) } else { None }),
                unsaved: properties.has_unsaved_changes,
                update_interval: properties.update_interval(),
            };
            saved.validate()?;
            windows.push(saved);
        }
        Ok(
            json!({"windows": windows, "failures": std::mem::take(&mut *self.failures.borrow_mut())}),
        )
    }

    fn restore(&self, arguments: &Value) -> Result<(), String> {
        if !arguments.is_null() {
            *self.deferred.borrow_mut() = serde_json::from_value(arguments["windows"].clone())
                .map_err(|error| error.to_string())?;
        }
        self.restore_registered();
        Ok(())
    }

    pub(super) fn restore_registered(&self) {
        if !self.restoration_ready.get() {
            return;
        }
        let windows = std::mem::take(&mut *self.deferred.borrow_mut());
        for mut window in windows {
            let policy = self
                .registrations
                .borrow()
                .get(&window.declaration_id)
                .map(|registration| registration.descriptor.instances);
            let Some(policy) = policy else {
                self.deferred.borrow_mut().push(window);
                continue;
            };
            if policy == EditorWindowInstances::Single {
                window.id = window.declaration_id.clone();
                if self.pending.borrow().contains_key(&window.id) {
                    continue;
                }
            }
            if self.closed_initializing.borrow().contains(&window.id) {
                continue;
            }
            let result: Result<(), String> = (|| {
                if self.pending.borrow().contains_key(&window.id) {
                    return Err("Duplicate restored window id".into());
                }
                let existing = self.get(&window.id).filter(|entry| {
                    self.initializing.get() && entry.declaration == window.declaration_id
                });
                if self.get(&window.id).is_some() && existing.is_none() {
                    return Err("Duplicate restored window id".into());
                }
                let entry = match existing {
                    Some(entry) => entry,
                    None => self.construct(window.id, &window.declaration_id)?,
                };
                self.with_code(&entry, |code| code.restore(&window.fields))?;
                {
                    let mut properties = entry.handle.properties_mut()?;
                    properties.title = window.title;
                    properties.min_size = window.min_size;
                    properties.max_size =
                        window.max_size.map(|value| value.unwrap_or(f32::INFINITY));
                    properties.has_unsaved_changes = window.unsaved;
                    properties.set_update_interval(window.update_interval)?;
                }
                if !self.current(&entry) {
                    self.pending
                        .borrow_mut()
                        .insert(entry.handle.id().into(), entry);
                }
                Ok(())
            })();
            if let Err(error) = result {
                self.failures.borrow_mut().push(format!(
                    "Rust editor window state could not restore: {error}"
                ));
            }
        }
    }
}

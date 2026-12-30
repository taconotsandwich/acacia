use super::*;
use crate::EditorSessionError;
pub(super) use crate::native::SavedWindow;

impl Windows {
    pub(crate) fn stage(&self, windows: Vec<SavedWindow>) -> Result<(), EditorSessionError> {
        self.ensure_running()?;
        self.initializing.set(true);
        self.restoration_ready.set(false);
        self.closed_initializing.borrow_mut().clear();
        *self.deferred.borrow_mut() = windows;
        Ok(())
    }

    pub(crate) fn call(&self, operation: &str, arguments: &Value) -> Result<Value, EditorSessionError> {
        self.ensure_running()?;
        let id = || {
            arguments
                .as_str()
                .ok_or(EditorSessionError::MissingArgument { name: "window id" })
        };
        match operation {
            "windowStage" => {
                self.stage(SavedWindow::decode_state(arguments)?)?;
                Ok(Value::Null)
            }
            "windowSnapshot" => {
                self.flush();
                let mut open = serde_json::Map::new();
                let mut close_prompts = vec![];
                for entry in self.entries() {
                    let properties = entry.handle.properties().ok();
                    let title = properties
                        .as_ref()
                        .map(|properties| properties.title.clone())
                        .unwrap_or_default();
                    let min_size = properties.as_ref().and_then(|properties| {
                        let [w, h] = properties.min_size;
                        (w.is_finite() && h.is_finite() && (w > 0.0 || h > 0.0)).then_some([w.max(0.0), h.max(0.0)])
                    });
                    let max_size = properties.as_ref().and_then(|properties| {
                        let w = properties.max_size[0];
                        let h = properties.max_size[1];
                        let w = (w.is_finite() && w > 0.0).then_some(w);
                        let h = (h.is_finite() && h > 0.0).then_some(h);
                        (w.is_some() || h.is_some()).then_some([w, h])
                    });
                    open.insert(
                        entry.handle.id().into(),
                        json!({
                            "declarationId": entry.declaration,
                            "instance": entry.handle.instance(),
                            "document": *entry.gui.document.borrow(),
                            "repaints": entry.handle.0.repaints.get(),
                            "title": title,
                            "minSize": min_size,
                            "maxSize": max_size,
                        }),
                    );
                    if let Some(prompt) = entry.pending_close.borrow().clone() {
                        close_prompts.push(prompt);
                    }
                }
                close_prompts.sort_by_key(|prompt| prompt["request"].as_u64());
                Ok(json!({
                    "registered": self.registered(),
                    "open": open,
                    "closePrompts": close_prompts,
                    "failures": std::mem::take(&mut *self.failures.borrow_mut()),
                }))
            }
            "windowOpen" => {
                self.open(id()?, false)?;
                Ok(Value::Null)
            }
            "windowClose" => {
                if let Some(entry) = self.get(id()?) {
                    entry.handle.close().map_err(|_| EditorSessionError::WindowRetired)?;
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
                let window = arguments["id"]
                    .as_str()
                    .ok_or(EditorSessionError::MissingArgument { name: "window id" })?;
                let asset = arguments["asset"]
                    .as_str()
                    .ok_or(EditorSessionError::MissingArgument { name: "asset id" })?;
                let path = arguments["path"]
                    .as_str()
                    .ok_or(EditorSessionError::MissingArgument { name: "asset path" })?;
                let entry = self
                    .get(window)
                    .ok_or_else(|| EditorSessionError::WindowNotOpen { id: window.to_owned() })?;
                self.with_code(&entry, |code| code.asset_opened(asset, path))?;
                Ok(Value::Null)
            }
            "windowVisibility" => {
                let ids = serde_json::from_value::<Vec<String>>(arguments.clone())
                    .map_err(EditorSessionError::DecodeArguments)?;
                self.visibility(&ids);
                Ok(Value::Null)
            }
            "windowFocus" => {
                self.focus(arguments["previous"].as_str(), arguments["current"].as_str());
                Ok(Value::Null)
            }
            "windowUpdate" => self
                .update(arguments.as_f64().ok_or(EditorSessionError::MissingArgument {
                    name: "window update time",
                })?)
                .map(|value| json!(value)),
            "windowPresent" => {
                self.present(arguments)?;
                Ok(Value::Null)
            }
            "windowOwns" => Ok(json!(arguments["id"].as_str().and_then(|id| self.get(id)).is_some_and(
                |entry| arguments["instance"].as_u64() == Some(entry.handle.instance())
                    && arguments["canvas"].as_u64() == Some(entry.gui.canvas.get())
                    && entry.gui.canvas.get() != 0
            ))),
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
                            self.registrations.borrow()[&entry.declaration].descriptor.instances
                                == EditorWindowInstances::Multiple
                        })
                        && let Err(error) = self.show(entry)
                    {
                        self.failures.borrow_mut().push(error.to_string());
                    }
                }
                if self.initializing.replace(false) {
                    self.closed_initializing.borrow_mut().clear();
                    let mut entries = self.entries();
                    entries.sort_by_key(|entry| entry.handle.instance());
                    for entry in entries {
                        if let Err(error) = self.enable(&entry) {
                            self.failures.borrow_mut().push(error.to_string());
                        }
                    }
                }
                Ok(json!(std::mem::take(&mut *self.failures.borrow_mut())))
            }
            _ => Err(EditorSessionError::UnknownOperation {
                operation: operation.to_owned(),
            }),
        }
    }

    fn present(&self, arguments: &Value) -> Result<(), EditorSessionError> {
        let canvases: std::collections::BTreeMap<String, u64> =
            serde_json::from_value(arguments.clone()).map_err(EditorSessionError::DecodeArguments)?;
        for (id, canvas) in canvases {
            let Some(entry) = self.get(&id) else {
                continue;
            };
            let previous = entry.gui.canvas.replace(canvas);
            if canvas == 0 {
                self.record(&entry, Err("The editor UI canvas is not mounted"));
                continue;
            }
            if previous != canvas {
                let mounted = self.with_code(&entry, |code| code.mounted());
                if let Err(error) = mounted {
                    self.record(&entry, Err(error));
                }
            }
            let failures = crate::gui::take_events(
                canvas,
                || {
                    let value = self.context.transport(crate::native::HostRequest::Presentation {
                        owner: crate::native::GuiTarget::Window { id: id.clone() },
                        instance: entry.handle.instance(),
                        canvas,
                        operation: crate::native::PresentationOperation::TakeEvents,
                    })?;
                    Ok(serde_json::from_value(value)?)
                },
                || self.current(&entry) && entry.gui.canvas.get() == canvas,
                |event| self.with_code(&entry, |code| code.action(event)),
            );
            for failure in failures {
                self.record(&entry, Err(failure));
            }
        }
        Ok(())
    }

    fn capture(&self) -> Result<Value, EditorSessionError> {
        let mut windows = vec![];
        for entry in self.entries() {
            let fields = self.with_code(&entry, |code| code.capture())?;
            let properties = entry
                .handle
                .properties()
                .map_err(|_| EditorSessionError::WindowPropertiesBorrowed)?;
            if !properties.min_size.iter().all(|value| value.is_finite())
                || properties.max_size.iter().any(|value| value.is_nan())
            {
                return Err(EditorSessionError::WindowInvalidSizes);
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
        Ok(json!({"windows": windows, "failures": std::mem::take(&mut *self.failures.borrow_mut())}))
    }

    fn restore(&self, arguments: &Value) -> Result<(), EditorSessionError> {
        if !arguments.is_null() {
            *self.deferred.borrow_mut() =
                serde_json::from_value(arguments["windows"].clone()).map_err(EditorSessionError::DecodeArguments)?;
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
            let result: Result<(), RestoreWindowError> = (|| {
                if self.pending.borrow().contains_key(&window.id) {
                    return Err(RestoreWindowError::DuplicateId);
                }
                let existing = self
                    .get(&window.id)
                    .filter(|entry| self.initializing.get() && entry.declaration == window.declaration_id);
                if self.get(&window.id).is_some() && existing.is_none() {
                    return Err(RestoreWindowError::DuplicateId);
                }
                let entry = match existing {
                    Some(entry) => entry,
                    None => self.construct(window.id, &window.declaration_id)?,
                };
                match self.with_code(&entry, |code| code.restore(&window.fields)) {
                    Ok(()) => {
                        let mut properties = entry.handle.properties_mut()?;
                        properties.title = window.title;
                        properties.min_size = window.min_size;
                        properties.max_size = window.max_size.map(|value| value.unwrap_or(f32::INFINITY));
                        properties.has_unsaved_changes = window.unsaved;
                        properties.set_update_interval(window.update_interval)?;
                    }
                    Err(error) => {
                        if let Some(tree) = tree_mismatch(&error) {
                            let at = if tree.path().is_empty() {
                                "the root".to_owned()
                            } else {
                                format!("'{}'", tree.path())
                            };
                            let detail = tree.detail().trim_end_matches('.');
                            let id = entry.handle.id();
                            self.failures.borrow_mut().push(format!(
                                "Rust editor window '{id}' state was dropped at {at} ({detail}); \
                                 the window opens with its defaults."
                            ));
                        } else {
                            return Err(error.into());
                        }
                    }
                }
                if !self.current(&entry) {
                    self.pending.borrow_mut().insert(entry.handle.id().into(), entry);
                }
                Ok(())
            })();
            if let Err(error) = result {
                self.failures
                    .borrow_mut()
                    .push(format!("Rust editor window state could not restore: {error}"));
            }
        }
    }
}

fn tree_mismatch(error: &EditorSessionError) -> Option<&acacia_tree::TreeError> {
    let EditorSessionError::Callback(callback) = error else {
        return None;
    };
    match callback.downcast_ref::<crate::WindowStateError>()? {
        crate::WindowStateError::Tree(tree) => Some(tree),
        _ => None,
    }
}

#[derive(Debug, thiserror::Error)]
enum RestoreWindowError {
    #[error("Duplicate restored window id")]
    DuplicateId,
    #[error("{0}")]
    Session(#[from] EditorSessionError),
    #[error("{0}")]
    Window(#[from] EditorWindowError),
}

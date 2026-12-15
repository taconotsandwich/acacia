use super::{registry::Entry, *};
use crate::EditorSessionError;

impl Windows {
    pub(super) fn request_close(&self, entry: &Entry) {
        if !self.current(entry) || entry.pending_close.borrow().is_some() {
            return;
        }
        let result: Result<(), CloseRequestError> = (|| {
            if !entry.handle.properties()?.has_unsaved_changes {
                self.close_open(entry, true);
                return Ok(());
            }
            let message = self.with_code(entry, |code| Ok(code.close_message()))?;
            if !self.current(entry) {
                return Ok(());
            }
            let title = entry.handle.properties()?.title.clone();
            let title = if title.trim().is_empty() {
                self.registrations.borrow()[&entry.declaration].descriptor.title.clone()
            } else {
                title
            };
            let request = self.token()?;
            *entry.pending_close.borrow_mut() = Some(
                json!({"id": entry.handle.id(), "instance": entry.handle.instance(), "request": request, "title": title, "message": if message.trim().is_empty() { "Save your changes before closing?" } else { &message } }),
            );
            Ok(())
        })();
        self.record(entry, result);
    }
    pub(super) fn close_open(&self, entry: &Entry, user: bool) {
        if !self.current(entry) {
            return;
        }
        let _removed = self.open.borrow_mut().remove(entry.handle.id());
        if self.initializing.get() && user {
            self.closed_initializing.borrow_mut().insert(entry.handle.id().into());
        }
        if self.focused.borrow().as_deref() == Some(entry.handle.id()) {
            self.focused.borrow_mut().take();
            self.record(entry, self.invoke(entry, "lostFocus"));
        }
        if entry.visible.replace(false) {
            self.record(entry, self.invoke(entry, "invisible"));
        }
        if entry.enabled.replace(false) {
            self.record(entry, self.invoke(entry, "disable"));
        }
        if user {
            self.record(entry, self.invoke(entry, "closed"));
        }
        entry.handle.0.active.set(false);
        self.failures.borrow_mut().extend(entry.gui.clear());
    }
    pub(super) fn complete_close(&self, arguments: &Value) -> Result<(), EditorSessionError> {
        let decision = arguments["decision"]
            .as_str()
            .ok_or(EditorSessionError::MissingArgument { name: "close decision" })?;
        if !matches!(decision, "save" | "discard" | "cancel") {
            return Err(EditorSessionError::InvalidArgument {
                name: "window close decision",
                value: decision.to_owned(),
            });
        }
        let Some(entry) = arguments["id"].as_str().and_then(|id| self.get(id)) else {
            return Ok(());
        };
        let expected = entry.pending_close.borrow().clone();
        let Some(expected) = expected else {
            return Ok(());
        };
        if expected["instance"] != arguments["instance"] || expected["request"] != arguments["request"] {
            return Ok(());
        }
        entry.pending_close.borrow_mut().take();
        if decision == "cancel" {
            return Ok(());
        }
        let result = self.invoke(&entry, decision);
        if result.is_err() && self.current(&entry) {
            entry
                .handle
                .properties_mut()
                .map_err(|_| EditorSessionError::WindowPropertiesBorrowed)?
                .has_unsaved_changes = true;
        }
        result?;
        self.close_open(&entry, true);
        Ok(())
    }
    pub(super) fn visibility(&self, ids: &[String]) {
        for entry in self.entries() {
            let visible = ids.iter().any(|id| id == entry.handle.id());
            if entry.visible.replace(visible) == visible {
                continue;
            }
            entry.next_update.set(None);
            if !visible && self.focused.borrow().as_deref() == Some(entry.handle.id()) {
                self.focus(Some(entry.handle.id()), None);
            }
            if self.current(&entry) {
                self.record(
                    &entry,
                    self.invoke(&entry, if visible { "visible" } else { "invisible" }),
                );
            }
        }
    }
    pub(super) fn focus(&self, previous: Option<&str>, current: Option<&str>) {
        if current.is_none() && self.focused.borrow().as_deref() != previous {
            return;
        }
        let next = current.and_then(|id| self.get(id)).filter(|entry| entry.visible.get());
        let current = next.as_ref().map(|entry| entry.handle.id());
        if self.focused.borrow().as_deref() == current {
            return;
        }
        let lost = self.focused.borrow_mut().take();
        if let Some(entry) = lost.and_then(|id| self.get(&id)) {
            self.record(&entry, self.invoke(&entry, "lostFocus"));
        }
        if let Some(entry) = next.filter(|entry| self.current(entry) && entry.visible.get()) {
            *self.focused.borrow_mut() = Some(entry.handle.id().into());
            self.record(&entry, self.invoke(&entry, "focus"));
        }
    }
    pub(super) fn update(&self, now: f64) -> Result<bool, EditorSessionError> {
        if !now.is_finite() || now < 0.0 {
            return Err(EditorSessionError::WindowInvalidUpdateTime);
        }
        let mut updated = false;
        for entry in self.entries() {
            if !self.current(&entry) || !entry.visible.get() || !entry.has_update {
                continue;
            }
            let interval = entry
                .handle
                .properties()
                .map_err(|_| EditorSessionError::WindowPropertiesBorrowed)?
                .update_interval()
                .as_secs_f64()
                * 1000.0;
            let Some(next) = entry.next_update.get() else {
                entry.next_update.set(Some(now + interval));
                continue;
            };
            if now < next {
                continue;
            }
            updated = true;
            self.record(&entry, self.invoke(&entry, "update"));
            if !self.current(&entry) {
                continue;
            }
            let interval = entry
                .handle
                .properties()
                .map_err(|_| EditorSessionError::WindowPropertiesBorrowed)?
                .update_interval()
                .as_secs_f64()
                * 1000.0;
            entry.next_update.set(Some(now + interval));
        }
        Ok(updated)
    }
    pub(crate) fn event(&self, event: &Value) -> Vec<String> {
        let callback = match event["kind"].as_str() {
            Some("selectionChanged") => "selection",
            Some("hierarchyChanged") => "hierarchy",
            Some("assetsChanged") => "project",
            _ => return vec![],
        };
        for entry in self.entries() {
            if self.current(&entry) {
                self.record(&entry, self.invoke(&entry, callback));
            }
        }
        std::mem::take(&mut *self.failures.borrow_mut())
    }
}

#[derive(Debug)]
enum CloseRequestError {
    Window(EditorWindowError),
    Session(EditorSessionError),
}

impl fmt::Display for CloseRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Window(error) => fmt::Display::fmt(error, f),
            Self::Session(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for CloseRequestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Window(error) => Some(error),
            Self::Session(error) => Some(error),
        }
    }
}

impl From<EditorWindowError> for CloseRequestError {
    fn from(error: EditorWindowError) -> Self {
        Self::Window(error)
    }
}

impl From<EditorSessionError> for CloseRequestError {
    fn from(error: EditorSessionError) -> Self {
        Self::Session(error)
    }
}

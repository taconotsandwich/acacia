use super::*;
use crate::{EditorSessionError, session::catch_panic};
use std::collections::BTreeMap;

pub(super) type Creator = Rc<dyn Fn(WindowHandle, Rc<GuiState>) -> Box<dyn WindowInstance>>;
pub(super) struct Registration {
    pub descriptor: EditorWindowDeclaration,
    pub type_id: std::any::TypeId,
    pub has_update: bool,
    pub create: Creator,
}
pub(super) struct Entry {
    pub declaration: String,
    pub handle: WindowHandle,
    pub code: RefCell<Option<Box<dyn WindowInstance>>>,
    pub gui: Rc<GuiState>,
    pub has_update: bool,
    pub visible: Cell<bool>,
    pub enabled: Cell<bool>,
    pub next_update: Cell<Option<f64>>,
    pub pending_close: RefCell<Option<Value>>,
    pub failures: Rc<RefCell<Vec<String>>>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.handle.0.active.set(false);
        self.failures.borrow_mut().extend(self.gui.clear());
        if let Some(code) = self.code.get_mut().take()
            && let Err(error) = catch_callback(|| {
                drop(code);
                Ok(())
            })
        {
            self.failures.borrow_mut().push(format!(
                "Dropping Rust editor window '{}' failed: {error}",
                self.handle.id()
            ));
        }
    }
}

pub(crate) struct Windows {
    pub(super) context: EditorContext,
    pub(super) registrations: RefCell<BTreeMap<String, Registration>>,
    pub(super) open: RefCell<BTreeMap<String, Rc<Entry>>>,
    pub(super) pending: RefCell<BTreeMap<String, Rc<Entry>>>,
    pub(super) deferred: RefCell<Vec<super::transport::SavedWindow>>,
    pub(super) focused: RefCell<Option<String>>,
    pub(super) depth: Cell<u32>,
    pub(super) retiring: Cell<bool>,
    pub(super) initializing: Cell<bool>,
    pub(super) restoration_ready: Cell<bool>,
    pub(super) closed_initializing: RefCell<std::collections::BTreeSet<String>>,
    pub(super) failures: Rc<RefCell<Vec<String>>>,
}

impl Windows {
    pub(crate) fn new(context: EditorContext) -> Self {
        let mut registrations = BTreeMap::new();
        let plugins = context.plugins();
        let declarations =
            acacia_script_rs::editor::document::declarations_from(&plugins.declaration_values(), plugins.level());
        for descriptor in declarations.windows {
            let mut factories = EDITOR_WINDOW_FACTORIES
                .iter()
                .filter(|factory| factory.id == descriptor.id && plugins.admits(factory.plugin));
            if let Some(factory) = factories.next()
                && factories.next().is_none()
            {
                registrations.insert(
                    descriptor.id.clone(),
                    Registration {
                        descriptor,
                        type_id: (factory.type_id)(),
                        has_update: factory.has_update,
                        create: Rc::new(factory.create),
                    },
                );
            }
        }
        Self {
            context,
            registrations: RefCell::new(registrations),
            open: Default::default(),
            pending: Default::default(),
            deferred: Default::default(),
            focused: Default::default(),
            depth: Cell::new(0),
            retiring: Cell::new(false),
            initializing: Cell::new(false),
            restoration_ready: Cell::new(true),
            closed_initializing: RefCell::default(),
            failures: Default::default(),
        }
    }
    pub(super) fn token(&self) -> Result<u64, EditorSessionError> {
        self.context
            .transport(crate::native::HostRequest::ClaimToken)
            .map_err(|error| EditorSessionError::HostRejected(error.to_string()))?
            .as_u64()
            .filter(|id| *id != 0)
            .ok_or(EditorSessionError::WindowInvalidToken)
    }
    pub(super) fn ensure_running(&self) -> Result<(), EditorSessionError> {
        self.context
            .check_active()
            .map_err(|_| EditorSessionError::SessionUnloaded)?;
        if self.retiring.get() {
            Err(EditorSessionError::WindowRetiring)
        } else {
            Ok(())
        }
    }
    pub(super) fn register(
        &self,
        descriptor: EditorWindowDeclaration,
        type_id: std::any::TypeId,
        has_update: bool,
        create: Creator,
    ) -> Result<(), EditorWindowError> {
        self.context.check_active()?;
        if self.retiring.get() {
            return Err(EditorWindowError::SessionRetiring);
        }
        acacia_script_manifest::editor::validate_declarations(
            &acacia_script_manifest::editor::ManagedEditorDeclarations {
                windows: vec![descriptor.clone()],
                ..Default::default()
            },
        )?;
        let mut registrations = self.registrations.borrow_mut();
        if registrations.contains_key(&descriptor.id) || self.open.borrow().contains_key(&descriptor.id) {
            return Err(EditorWindowError::DuplicateWindowId { id: descriptor.id });
        }
        registrations.insert(
            descriptor.id.clone(),
            Registration {
                descriptor,
                type_id,
                has_update,
                create,
            },
        );
        drop(registrations);
        self.restore_registered();
        Ok(())
    }
    pub(super) fn registered(&self) -> Vec<EditorWindowDeclaration> {
        let mut result: Vec<_> = self
            .registrations
            .borrow()
            .values()
            .map(|entry| entry.descriptor.clone())
            .collect();
        result.sort_by(|a, b| (&a.category, &a.title, &a.id).cmp(&(&b.category, &b.title, &b.id)));
        result
    }
    pub(super) fn get(&self, id: &str) -> Option<Rc<Entry>> {
        self.open.borrow().get(id).cloned()
    }
    pub(super) fn ids(&self) -> Vec<String> {
        self.open.borrow().keys().cloned().collect()
    }
    pub(super) fn entries(&self) -> Vec<Rc<Entry>> {
        self.open.borrow().values().cloned().collect()
    }
    pub(super) fn current(&self, entry: &Entry) -> bool {
        self.get(entry.handle.id())
            .is_some_and(|open| open.handle.instance() == entry.handle.instance())
    }
    pub(super) fn find(&self, declaration: &str) -> Option<WindowHandle> {
        self.entries()
            .into_iter()
            .filter(|entry| entry.declaration == declaration)
            .min_by_key(|entry| entry.handle.instance())
            .map(|entry| entry.handle.clone())
    }
    pub(super) fn find_type<T: EditorWindow>(&self) -> Option<WindowHandle> {
        let registrations = self.registrations.borrow();
        self.entries()
            .into_iter()
            .filter(|entry| {
                registrations
                    .get(&entry.declaration)
                    .is_some_and(|registration| registration.type_id == std::any::TypeId::of::<T>())
            })
            .min_by_key(|entry| entry.handle.instance())
            .map(|entry| entry.handle.clone())
    }
    pub(super) fn declaration<T: EditorWindow>(&self) -> Result<String, EditorWindowError> {
        let registrations = self.registrations.borrow();
        let matching: Vec<_> = registrations
            .values()
            .filter(|registration| registration.type_id == std::any::TypeId::of::<T>())
            .collect();
        if matching.len() != 1 {
            return Err(EditorWindowError::AmbiguousRegistration);
        }
        Ok(matching[0].descriptor.id.clone())
    }

    pub(super) fn construct(&self, id: String, declaration: &str) -> Result<Rc<Entry>, EditorSessionError> {
        let (has_update, create) = self
            .registrations
            .borrow()
            .get(declaration)
            .map(|registration| (registration.has_update, registration.create.clone()))
            .ok_or_else(|| EditorSessionError::MissingHandler {
                kind: "editor window",
                id: declaration.to_owned(),
            })?;
        let handle = WindowHandle(Rc::new(Handle {
            id,
            instance: self.token()?,
            active: Cell::new(true),
            context: self.context.clone(),
            properties: RefCell::default(),
            repaints: Cell::new(0),
            close_requested: Cell::new(false),
        }));
        let gui = Rc::new(GuiState::default());
        let code = catch_panic(
            || Ok(create(handle.clone(), gui.clone())),
            EditorSessionError::CallbackPanicked,
        )?;
        Ok(Rc::new(Entry {
            declaration: declaration.into(),
            handle,
            code: RefCell::new(Some(code)),
            gui,
            has_update,
            visible: Cell::new(false),
            enabled: Cell::new(false),
            next_update: Cell::new(None),
            pending_close: RefCell::new(None),
            failures: self.failures.clone(),
        }))
    }
    pub(super) fn open(&self, declaration: &str, create_new: bool) -> Result<WindowHandle, EditorSessionError> {
        self.ensure_running()?;
        self.restore_registered();
        if !create_new && let Some(open) = self.get(declaration) {
            return Ok(open.handle.clone());
        }
        let policy = self
            .registrations
            .borrow()
            .get(declaration)
            .ok_or_else(|| EditorSessionError::MissingHandler {
                kind: "editor window",
                id: declaration.to_owned(),
            })?
            .descriptor
            .instances;
        let existing = self.find(declaration);
        if create_new && existing.is_some() && policy == EditorWindowInstances::Single {
            return Err(EditorSessionError::WindowSingleInstanceOnly {
                id: declaration.to_owned(),
            });
        }
        let id = if self.get(declaration).is_some() {
            loop {
                let id = format!("{declaration}:{}", self.token()?);
                if self.get(&id).is_none()
                    && !self.registrations.borrow().contains_key(&id)
                    && !self.pending.borrow().contains_key(&id)
                    && !self.deferred.borrow().iter().any(|window| window.id == id)
                {
                    break id;
                }
            }
        } else {
            declaration.to_owned()
        };
        let restored = self.pending.borrow_mut().remove(&id);
        let entry = match restored {
            Some(entry) => entry,
            None => self.construct(id, declaration)?,
        };
        self.show(entry)
    }
    pub(super) fn show(&self, entry: Rc<Entry>) -> Result<WindowHandle, EditorSessionError> {
        self.open.borrow_mut().insert(entry.handle.id().into(), entry.clone());
        if self.initializing.get() {
            return Ok(entry.handle.clone());
        }
        self.enable(&entry)?;
        Ok(entry.handle.clone())
    }
    pub(super) fn enable(&self, entry: &Rc<Entry>) -> Result<(), EditorSessionError> {
        if !self.current(entry) || entry.enabled.replace(true) {
            return Ok(());
        }
        let result = self.invoke(entry, "enable").and_then(|()| {
            if self.current(entry) {
                self.invoke(entry, "gui")
            } else {
                Ok(())
            }
        });
        if let Err(error) = result {
            self.close_open(entry, false);
            return Err(EditorSessionError::WindowOpenFailed {
                id: entry.handle.id().to_owned(),
                source: Box::new(error),
            });
        }
        Ok(())
    }

    pub(super) fn invoke(&self, entry: &Entry, callback: &str) -> Result<(), EditorSessionError> {
        self.with_code(entry, |code| code.invoke(callback))
    }
    pub(super) fn with_code<T>(
        &self,
        entry: &Entry,
        callback: impl FnOnce(&mut dyn WindowInstance) -> Result<T, EditorSessionError>,
    ) -> Result<T, EditorSessionError> {
        self.depth.set(self.depth.get() + 1);
        let result = catch_panic(
            || {
                let mut code = entry
                    .code
                    .try_borrow_mut()
                    .map_err(|_| EditorSessionError::CallbackReentered {
                        kind: "editor window",
                        id: entry.handle.id().to_owned(),
                    })?;
                callback(code.as_deref_mut().ok_or(EditorSessionError::WindowRetired)?)
            },
            EditorSessionError::CallbackPanicked,
        );
        self.depth.set(self.depth.get() - 1);
        self.flush();
        result
    }
    pub(super) fn record<E: std::fmt::Display>(&self, entry: &Entry, result: Result<(), E>) {
        if let Err(error) = result {
            self.failures.borrow_mut().push(format!(
                "Rust editor window '{}' callback failed: {error}",
                entry.handle.id()
            ));
        }
    }
    pub(crate) fn flush(&self) {
        if self.depth.get() != 0 || self.retiring.get() {
            return;
        }
        for entry in self.entries() {
            if entry.handle.0.close_requested.replace(false) {
                self.request_close(&entry);
            }
        }
    }

    pub(crate) fn retire(&self) -> Vec<String> {
        if self.retiring.replace(true) {
            return vec![];
        }
        let entries = std::mem::take(&mut *self.open.borrow_mut());
        self.focused.borrow_mut().take();
        for entry in entries.into_values() {
            if entry.enabled.replace(false) {
                self.record(&entry, self.invoke(&entry, "disable"));
            }
            entry.handle.0.active.set(false);
            self.failures.borrow_mut().extend(entry.gui.clear());
        }
        self.deferred.borrow_mut().clear();
        for entry in std::mem::take(&mut *self.pending.borrow_mut()).into_values() {
            entry.handle.0.active.set(false);
            self.failures.borrow_mut().extend(entry.gui.clear());
        }
        let registrations = std::mem::take(&mut *self.registrations.borrow_mut());
        for registration in registrations.into_values() {
            if let Err(error) = catch_callback(|| {
                drop(registration);
                Ok(())
            }) {
                self.failures
                    .borrow_mut()
                    .push(format!("Dropping a Rust window factory failed: {error}"));
            }
        }
        std::mem::take(&mut *self.failures.borrow_mut())
    }
}

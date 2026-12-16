use super::*;
use crate::{EditorSessionError, native::GuiTarget, session::catch_panic};
use acacia_script_host::{
    editor::EDITOR_DECLARATIONS, editor::EditorDeclarationKind, editor::document::ordered_declarations,
};
use std::{cell::Cell, collections::BTreeMap};

type Factory = Rc<dyn Fn() -> Box<dyn PanelInstance>>;
type StaticFactory = fn() -> Box<dyn PanelInstance>;
struct Registration {
    descriptor: EditorOverlayDeclaration,
    create: Factory,
}

pub(crate) struct Panels {
    pub(super) context: EditorContext,
    overlays: RefCell<BTreeMap<String, Registration>>,
    pub(super) viewports: RefCell<BTreeMap<String, Vec<Rc<LivePanel>>>>,
    pages: BTreeMap<String, Option<StaticFactory>>,
    page_instances: RefCell<BTreeMap<String, Code>>,
    pub(super) shown: RefCell<Option<Rc<LivePanel>>>,
    pub(super) failures: RefCell<Vec<String>>,
    changing: Cell<bool>,
    stopped: Cell<bool>,
}

impl Panels {
    pub fn new(context: EditorContext) -> Self {
        let mut overlays = BTreeMap::new();
        let mut pages = BTreeMap::new();
        for entry in ordered_declarations(&EDITOR_DECLARATIONS)
            .into_iter()
            .filter(|entry| context.plugins().admits(entry.plugin))
        {
            let create = EDITOR_PANEL_FACTORIES
                .iter()
                .find(|factory| std::ptr::eq(factory.declaration, entry))
                .map(|factory| factory.create);
            match &entry.kind {
                EditorDeclarationKind::Overlay(overlay) => {
                    if let Some(create) = create {
                        overlays.entry(overlay.id.into()).or_insert(Registration {
                            descriptor: EditorOverlayDeclaration {
                                id: overlay.id.into(),
                                title: overlay.title.into(),
                                default_display: overlay.default_display,
                            },
                            create: Rc::new(create),
                        });
                    }
                }
                EditorDeclarationKind::SettingsPage(page) => {
                    pages.entry(page.path.into()).or_insert(create);
                }
                _ => {}
            }
        }
        Self {
            context,
            overlays: RefCell::new(overlays),
            viewports: RefCell::default(),
            pages,
            page_instances: RefCell::default(),
            shown: RefCell::default(),
            failures: RefCell::default(),
            changing: Cell::new(false),
            stopped: Cell::new(false),
        }
    }
    pub fn register(&self, descriptor: EditorOverlayDeclaration, create: Factory) -> Result<(), EditorOverlayError> {
        self.context.check_active()?;
        if self.stopped.get() || descriptor.id.trim().is_empty() || descriptor.id.trim() != descriptor.id {
            return Err(EditorOverlayError::InvalidRegistration);
        }
        let mut registrations = self.overlays.borrow_mut();
        if registrations.contains_key(&descriptor.id) {
            return Err(EditorOverlayError::DuplicateOverlayId { id: descriptor.id });
        }
        registrations.insert(descriptor.id.clone(), Registration { descriptor, create });
        Ok(())
    }
    pub fn registered(&self) -> Vec<EditorOverlayDeclaration> {
        self.overlays
            .borrow()
            .values()
            .map(|entry| entry.descriptor.clone())
            .collect()
    }
    pub(super) fn change(
        &self,
        callback: impl FnOnce() -> Result<(), EditorSessionError>,
    ) -> Result<(), EditorSessionError> {
        if self.stopped.get() {
            return Err(EditorSessionError::SessionUnloaded);
        }
        if self.changing.replace(true) {
            return Err(EditorSessionError::LifecycleReentered { kind: "editor panel" });
        }
        let result = catch_panic(callback, EditorSessionError::CallbackPanicked);
        self.changing.set(false);
        result
    }
    pub(super) fn open(&self, viewport: &str) -> Result<(), EditorSessionError> {
        if self.viewports.borrow().contains_key(viewport) {
            return Ok(());
        }
        self.viewports.borrow_mut().insert(viewport.into(), vec![]);
        let registrations: Vec<_> = self
            .overlays
            .borrow()
            .iter()
            .map(|(id, entry)| (id.clone(), entry.create.clone()))
            .collect();
        let mut failures = vec![];
        for (id, create) in registrations {
            let result: Result<(), PanelOpenError> = catch_panic(
                || {
                    let code = Rc::new(RefCell::new(catch_callback(|| create())?));
                    catch_panic(
                        || code.borrow_mut().created(viewport),
                        EditorSessionError::CallbackPanicked,
                    )?;
                    let panel = LivePanel::new(
                        self.context.clone(),
                        GuiTarget::Overlay {
                            viewport: viewport.into(),
                            id: id.clone(),
                        },
                        code,
                    )?;
                    self.viewports.borrow_mut().get_mut(viewport).unwrap().push(panel);
                    Ok(())
                },
                |panic| PanelOpenError::from(EditorSessionError::CallbackPanicked(panic)),
            );
            if let Err(error) = result {
                failures.push(format!("Rust overlay '{id}': {error}"));
            }
        }
        Ok(acacia_editor_protocol::join_failures(failures)?)
    }
    pub(super) fn close(&self, viewport: &str) -> Result<(), EditorSessionError> {
        let panels = self.viewports.borrow_mut().remove(viewport).unwrap_or_default();
        let mut failures = vec![];
        for panel in panels.into_iter().rev() {
            failures.extend(panel.retire());
            failures.extend(catch_callback(|| drop(panel)).err().map(|panic| panic.0));
        }
        Ok(acacia_editor_protocol::join_failures(failures)?)
    }
    pub(super) fn show(&self, path: Option<&str>) -> Result<(), EditorSessionError> {
        if self.shown.borrow().as_ref().is_some_and(|panel| matches!(&panel.surface.target, GuiTarget::SettingsPage { path: current } if Some(current.as_str()) == path)) { return Ok(()); }
        let factory = path
            .map(|path| {
                self.pages
                    .get(path)
                    .copied()
                    .flatten()
                    .ok_or_else(|| EditorSessionError::MissingHandler {
                        kind: "settings page",
                        id: path.to_owned(),
                    })
            })
            .transpose()?;
        let old = self.shown.borrow_mut().take();
        let mut failures = old.map_or_else(Vec::new, |panel| panel.retire());
        if let (Some(path), Some(create)) = (path, factory) {
            let result: Result<(), PanelOpenError> = (|| {
                let existing = self.page_instances.borrow().get(path).cloned();
                let code = match existing {
                    Some(code) => code,
                    None => {
                        let code = Rc::new(RefCell::new(catch_callback(create)?));
                        self.page_instances.borrow_mut().insert(path.into(), code.clone());
                        code
                    }
                };
                *self.shown.borrow_mut() = Some(LivePanel::new(
                    self.context.clone(),
                    GuiTarget::SettingsPage { path: path.into() },
                    code,
                )?);
                Ok(())
            })();
            failures.extend(result.err().map(|error| error.to_string()));
        }
        Ok(acacia_editor_protocol::join_failures(failures)?)
    }
    pub fn retire(&self) -> Vec<String> {
        if self.stopped.replace(true) {
            return vec![];
        }
        let mut failures = vec![];
        let ids: Vec<_> = self.viewports.borrow().keys().cloned().collect();
        for id in ids {
            failures.extend(self.close(&id).err().map(|error| error.to_string()));
        }
        failures.extend(self.show(None).err().map(|error| error.to_string()));
        for (_, entry) in std::mem::take(&mut *self.overlays.borrow_mut()) {
            failures.extend(catch_callback(|| drop(entry)).err().map(|panic| panic.0));
        }
        let values = std::mem::take(&mut *self.page_instances.borrow_mut());
        for (_, value) in values {
            failures.extend(catch_callback(|| drop(value)).err().map(|panic| panic.0));
        }
        failures.extend(std::mem::take(&mut *self.failures.borrow_mut()));
        failures
    }
}

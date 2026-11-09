use super::*;
use crate::native::GuiTarget;
use acacia_script_rs::editor::{
    EDITOR_DECLARATIONS, EditorDeclarationKind, document::ordered_declarations,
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
    pub fn register(
        &self,
        descriptor: EditorOverlayDeclaration,
        create: Factory,
    ) -> Result<(), String> {
        self.context.check_active()?;
        if self.stopped.get()
            || descriptor.id.trim().is_empty()
            || descriptor.id.trim() != descriptor.id
        {
            return Err("Invalid editor overlay registration".into());
        }
        let mut registrations = self.overlays.borrow_mut();
        if registrations.contains_key(&descriptor.id) {
            return Err("An overlay with this id is already registered".into());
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
        callback: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if self.stopped.get() {
            return Err("The Rust panel session has unloaded".into());
        }
        if self.changing.replace(true) {
            return Err("The editor panel lifecycle is already running".into());
        }
        let result = catch_callback(callback);
        self.changing.set(false);
        result
    }
    pub(super) fn open(&self, viewport: &str) -> Result<(), String> {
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
            let result: Result<(), String> = catch_callback(|| {
                let code = Rc::new(RefCell::new(catch_callback(|| Ok(create()))?));
                catch_callback(|| code.borrow_mut().created(viewport))?;
                let panel = LivePanel::new(
                    self.context.clone(),
                    GuiTarget::Overlay {
                        viewport: viewport.into(),
                        id: id.clone(),
                    },
                    code,
                )?;
                self.viewports
                    .borrow_mut()
                    .get_mut(viewport)
                    .unwrap()
                    .push(panel);
                Ok(())
            });
            if let Err(error) = result {
                failures.push(format!("Rust overlay '{id}': {error}"));
            }
        }
        joined(failures)
    }
    pub(super) fn close(&self, viewport: &str) -> Result<(), String> {
        let panels = self
            .viewports
            .borrow_mut()
            .remove(viewport)
            .unwrap_or_default();
        let mut failures = vec![];
        for panel in panels.into_iter().rev() {
            failures.extend(panel.retire());
            failures.extend(
                catch_callback(|| {
                    drop(panel);
                    Ok(())
                })
                .err(),
            );
        }
        joined(failures)
    }
    pub(super) fn show(&self, path: Option<&str>) -> Result<(), String> {
        if self.shown.borrow().as_ref().is_some_and(|panel| matches!(&panel.surface.target, GuiTarget::SettingsPage { path: current } if Some(current.as_str()) == path)) { return Ok(()); }
        let factory = path
            .map(|path| {
                self.pages
                    .get(path)
                    .copied()
                    .flatten()
                    .ok_or_else(|| format!("No executable Rust settings page for '{path}'"))
            })
            .transpose()?;
        let old = self.shown.borrow_mut().take();
        let mut failures = old.map_or_else(Vec::new, |panel| panel.retire());
        if let (Some(path), Some(create)) = (path, factory) {
            let result: Result<(), String> = (|| {
                let existing = self.page_instances.borrow().get(path).cloned();
                let code = match existing {
                    Some(code) => code,
                    None => {
                        let code = Rc::new(RefCell::new(catch_callback(|| Ok(create()))?));
                        self.page_instances
                            .borrow_mut()
                            .insert(path.into(), code.clone());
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
            failures.extend(result.err());
        }
        joined(failures)
    }
    pub fn retire(&self) -> Vec<String> {
        if self.stopped.replace(true) {
            return vec![];
        }
        let mut failures = vec![];
        let ids: Vec<_> = self.viewports.borrow().keys().cloned().collect();
        for id in ids {
            failures.extend(self.close(&id).err());
        }
        failures.extend(self.show(None).err());
        for (_, entry) in std::mem::take(&mut *self.overlays.borrow_mut()) {
            failures.extend(
                catch_callback(|| {
                    drop(entry);
                    Ok(())
                })
                .err(),
            );
        }
        let values = std::mem::take(&mut *self.page_instances.borrow_mut());
        for (_, value) in values {
            failures.extend(
                catch_callback(|| {
                    drop(value);
                    Ok(())
                })
                .err(),
            );
        }
        failures.extend(std::mem::take(&mut *self.failures.borrow_mut()));
        failures
    }
}

fn joined(failures: Vec<String>) -> Result<(), String> {
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

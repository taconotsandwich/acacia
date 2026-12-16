use super::*;
use crate::{
    EditorContext, EditorSessionError,
    native::GuiTarget,
    session::{catch_callback, catch_panic},
};
use acacia_script_host::{
    editor::EDITOR_DECLARATIONS, editor::EditorDeclarationKind, editor::document::ordered_declarations,
};
use std::{cell::RefCell, collections::BTreeMap};

pub(super) type ComponentFactory = fn() -> Rc<dyn ComponentInstance>;
pub(super) type DrawerFactory = fn(Rc<Surface>, Rc<GuiState>, FieldHandle) -> Box<dyn InspectorGuiInstance>;

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Section {
    pub id: String,
    /// The primary node, which `nodes` lists first.
    pub node: String,
    /// Every node the section shows, in selection order.
    pub nodes: Vec<String>,
    pub component_type: String,
    pub field: Option<DrawnField>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DrawnField {
    pub path: String,
    pub label: String,
    pub attribute: String,
    pub arguments: Value,
}
pub(super) struct Entry {
    pub section: Section,
    pub surface: Rc<Surface>,
    pub gui: Rc<GuiState>,
    pub defaults: Rc<Cell<Option<&'static str>>>,
    component: Option<Rc<dyn ComponentInstance>>,
    pub code: RefCell<Option<Box<dyn InspectorGuiInstance>>>,
}
impl Entry {
    pub fn retire(&self) -> Vec<String> {
        let mut errors = vec![];
        if let Some(component) = &self.component {
            errors.extend(
                catch_panic(|| component.disable(), EditorSessionError::CallbackPanicked)
                    .err()
                    .map(|error| error.to_string()),
            );
        }
        self.surface.active.set(false);
        errors.extend(self.gui.clear());
        let old = self.code.borrow_mut().take();
        errors.extend(catch_callback(|| drop(old)).err().map(|panic| panic.0));
        errors
    }
    pub fn layout(&self) -> Value {
        json!({"id": self.section.id, "document": *self.gui.document.borrow(), "defaultFields": self.defaults.get(), "instance": self.surface.instance})
    }
}

#[derive(Debug)]
struct InspectorOpenError {
    primary: EditorSessionError,
    cleanup: Vec<String>,
}

impl std::fmt::Display for InspectorOpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.primary)?;
        for failure in &self.cleanup {
            write!(f, "\n{failure}")?;
        }
        Ok(())
    }
}

impl std::error::Error for InspectorOpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.primary)
    }
}

impl From<EditorSessionError> for InspectorOpenError {
    fn from(primary: EditorSessionError) -> Self {
        Self {
            primary,
            cleanup: Vec::new(),
        }
    }
}

#[derive(Clone)]
enum FactoryLookup {
    Missing { kind: &'static str, id: String },
    Duplicate { kind: &'static str, id: String },
}

impl FactoryLookup {
    fn into_error(self) -> EditorSessionError {
        match self {
            Self::Missing { kind, id } => EditorSessionError::MissingHandler { kind, id },
            Self::Duplicate { kind, id } => EditorSessionError::DuplicateHandler { kind, id },
        }
    }
}

pub(crate) struct Inspectors {
    pub(super) context: EditorContext,
    components: BTreeMap<String, Result<ComponentFactory, FactoryLookup>>,
    drawers: BTreeMap<String, Result<DrawerFactory, FactoryLookup>>,
    cached: RefCell<BTreeMap<String, Rc<dyn ComponentInstance>>>,
    pub(super) shown: RefCell<BTreeMap<String, Rc<Entry>>>,
    pub(super) failures: RefCell<Vec<String>>,
    changing: Cell<bool>,
    stopped: Cell<bool>,
}
impl Inspectors {
    pub fn new(context: EditorContext) -> Self {
        let mut components = BTreeMap::new();
        let mut drawers = BTreeMap::new();
        for declaration in ordered_declarations(&EDITOR_DECLARATIONS)
            .into_iter()
            .filter(|declaration| context.plugins().admits(declaration.plugin))
        {
            let factory = EDITOR_INSPECTOR_FACTORIES
                .iter()
                .find(|factory| std::ptr::eq(factory.declaration, declaration));
            match declaration.kind {
                EditorDeclarationKind::ComponentEditor(component) => {
                    let create = factory
                        .and_then(|factory| match factory.create {
                            InspectorFactoryKind::Component(create) => Some(create),
                            _ => None,
                        })
                        .ok_or_else(|| FactoryLookup::Missing {
                            kind: "component editor",
                            id: component.component_type.to_owned(),
                        });
                    insert(&mut components, "component editor", component.component_type, create);
                }
                EditorDeclarationKind::FieldDrawer(drawer) => {
                    let key = acacia_script_host::inspector_keys::inspector_attribute_key(drawer.attribute);
                    let create = factory
                        .and_then(|factory| match factory.create {
                            InspectorFactoryKind::Drawer(create) => Some(create),
                            _ => None,
                        })
                        .ok_or_else(|| FactoryLookup::Missing {
                            kind: "field drawer",
                            id: key.clone(),
                        });
                    insert(&mut drawers, "field drawer", &key, create);
                }
                _ => {}
            }
        }
        Self {
            context,
            components,
            drawers,
            cached: RefCell::default(),
            shown: RefCell::default(),
            failures: RefCell::default(),
            changing: Cell::new(false),
            stopped: Cell::new(false),
        }
    }
    pub(super) fn component(&self, key: &str) -> Result<Rc<dyn ComponentInstance>, EditorSessionError> {
        if let Some(value) = self.cached.borrow().get(key).cloned() {
            return Ok(value);
        }
        let create = self
            .components
            .get(key)
            .ok_or_else(|| EditorSessionError::MissingHandler {
                kind: "component editor",
                id: key.to_owned(),
            })?
            .as_ref()
            .map_err(|lookup| lookup.clone().into_error())?;
        let value = catch_panic(|| Ok(create()), EditorSessionError::CallbackPanicked)?;
        self.cached.borrow_mut().insert(key.into(), value.clone());
        Ok(value)
    }
    fn empty(&self, section: Section, fallback: bool) -> Result<Rc<Entry>, EditorSessionError> {
        let surface = Surface::new(
            self.context.clone(),
            GuiTarget::Inspector {
                section: section.id.clone(),
            },
        )?;
        let defaults = if fallback && section.field.is_none() {
            Some("before")
        } else {
            None
        };
        Ok(Rc::new(Entry {
            section,
            surface,
            gui: Rc::default(),
            defaults: Rc::new(Cell::new(defaults)),
            component: None,
            code: RefCell::default(),
        }))
    }
    fn open(&self, section: Section) -> Result<Rc<Entry>, InspectorOpenError> {
        let mut entry = self.empty(section, false)?;
        let result: Result<(), EditorSessionError> = (|| {
            if let Some(field) = &entry.section.field {
                let create = self
                    .drawers
                    .get(&field.attribute)
                    .ok_or_else(|| EditorSessionError::MissingHandler {
                        kind: "field drawer",
                        id: field.attribute.clone(),
                    })?
                    .as_ref()
                    .map_err(|lookup| lookup.clone().into_error())?;
                let handle = FieldHandle {
                    nodes: entry.section.nodes.clone(),
                    component: entry.section.component_type.clone(),
                    path: field.path.clone(),
                    display_name: field.label.clone(),
                    arguments: field.arguments.clone(),
                };
                let code = catch_callback(|| create(entry.surface.clone(), entry.gui.clone(), handle))?;
                *entry.code.borrow_mut() = Some(code);
            } else {
                let component = self.component(&entry.section.component_type)?;
                Rc::get_mut(&mut entry)
                    .expect("the section is not published yet")
                    .component = Some(component.clone());
                catch_panic(|| component.enable(), EditorSessionError::CallbackPanicked)?;
                let code = component.gui(
                    entry.surface.clone(),
                    entry.gui.clone(),
                    entry.defaults.clone(),
                    entry.section.nodes.clone(),
                );
                *entry.code.borrow_mut() = Some(code);
            }
            catch_panic(
                || entry.code.borrow_mut().as_mut().unwrap().create(),
                EditorSessionError::CallbackPanicked,
            )
        })();
        if let Err(primary) = result {
            let mut cleanup = entry.retire();
            cleanup.extend(catch_callback(|| drop(entry)).err().map(|panic| panic.0));
            return Err(InspectorOpenError { primary, cleanup });
        }
        Ok(entry)
    }
    pub(super) fn show(&self, sections: Vec<Section>) -> Result<Value, EditorSessionError> {
        if self.stopped.get() {
            return Err(EditorSessionError::SessionUnloaded);
        }
        if let Some(section) = sections
            .iter()
            .find(|section| section.nodes.first() != Some(&section.node))
        {
            return Err(EditorSessionError::InspectorInvalidSection { id: section.id.clone() });
        }
        if self.changing.replace(true) {
            return Err(EditorSessionError::LifecycleReentered { kind: "inspector" });
        }
        let result = catch_panic(
            || {
                let mut desired = BTreeMap::new();
                for section in &sections {
                    desired.entry(section.id.clone()).or_insert(section.clone());
                }
                let gone: Vec<_> = self
                    .shown
                    .borrow()
                    .iter()
                    .filter(|(id, entry)| desired.get(*id) != Some(&entry.section))
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in gone {
                    self.close(&id);
                }
                let mut layouts = vec![];
                for section in sections {
                    let exists = self.shown.borrow().contains_key(&section.id);
                    if !exists {
                        let entry = match self.open(section.clone()) {
                            Ok(entry) => entry,
                            Err(error) => {
                                self.failures
                                    .borrow_mut()
                                    .push(format!("Rust inspector GUI '{}': {error}", section.id));
                                self.empty(section.clone(), true)?
                            }
                        };
                        self.shown.borrow_mut().insert(section.id.clone(), entry);
                    }
                    layouts.push(self.shown.borrow()[&section.id].layout());
                }
                Ok(json!(layouts))
            },
            EditorSessionError::CallbackPanicked,
        );
        self.changing.set(false);
        result
    }
    fn close(&self, id: &str) {
        let entry = self.shown.borrow_mut().remove(id);
        if let Some(entry) = entry {
            let errors = entry.retire();
            self.failures.borrow_mut().extend(errors);
            let error = catch_callback(|| drop(entry)).err().map(|panic| panic.0);
            self.failures.borrow_mut().extend(error);
        }
    }
    pub fn retire(&self) -> Vec<String> {
        if self.stopped.replace(true) {
            return vec![];
        }
        let ids: Vec<_> = self.shown.borrow().keys().cloned().collect();
        for id in ids {
            self.close(&id);
        }
        let old = std::mem::take(&mut *self.cached.borrow_mut());
        for (_, value) in old {
            let error = catch_callback(|| drop(value)).err().map(|panic| panic.0);
            self.failures.borrow_mut().extend(error);
        }
        std::mem::take(&mut *self.failures.borrow_mut())
    }
}
fn insert<T>(
    entries: &mut BTreeMap<String, Result<T, FactoryLookup>>,
    kind: &'static str,
    key: &str,
    value: Result<T, FactoryLookup>,
) {
    if entries.insert(key.into(), value).is_some() {
        entries.insert(
            key.into(),
            Err(FactoryLookup::Duplicate {
                kind,
                id: key.to_owned(),
            }),
        );
    }
}

use std::fmt;

use super::*;
use crate::EditorGuiError;

/// Why an [`InspectorGui`] operation failed.
#[derive(Debug)]
pub enum InspectorGuiError {
    EditorGui(EditorGuiError),
    DefaultFieldsAlreadyAdded,
}

impl fmt::Display for InspectorGuiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorGui(error) => fmt::Display::fmt(error, f),
            Self::DefaultFieldsAlreadyAdded => {
                f.write_str("The default fields were already added to this inspector GUI")
            }
        }
    }
}

impl std::error::Error for InspectorGuiError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorGui(error) => Some(error),
            Self::DefaultFieldsAlreadyAdded => None,
        }
    }
}

impl From<EditorGuiError> for InspectorGuiError {
    fn from(error: EditorGuiError) -> Self {
        Self::EditorGui(error)
    }
}

pub struct InspectorGui<T: ComponentEditor> {
    pub(super) gui: EditorGui<Rc<T>>,
    nodes: Vec<String>,
    state: Rc<GuiState>,
    defaults: Rc<Cell<Option<&'static str>>>,
}
impl<T: ComponentEditor> Clone for InspectorGui<T> {
    fn clone(&self) -> Self {
        Self {
            gui: self.gui.clone(),
            nodes: self.nodes.clone(),
            state: self.state.clone(),
            defaults: self.defaults.clone(),
        }
    }
}
impl<T: ComponentEditor> std::ops::Deref for InspectorGui<T> {
    type Target = EditorGui<Rc<T>>;
    fn deref(&self) -> &Self::Target {
        &self.gui
    }
}
impl<T: ComponentEditor> InspectorGui<T> {
    pub(super) fn new(
        surface: Rc<Surface>,
        state: Rc<GuiState>,
        defaults: Rc<Cell<Option<&'static str>>>,
        nodes: Vec<String>,
    ) -> Self {
        Self {
            gui: EditorGui::for_owner(GuiOwner::Surface(surface), state.clone()),
            state,
            defaults,
            nodes,
        }
    }
    /// The primary node whose component the section shows, first in `nodes`.
    pub fn node(&self) -> &str {
        &self.nodes[0]
    }
    /// Every node whose component the section shows, in selection order.
    pub fn nodes(&self) -> &[String] {
        &self.nodes
    }
    pub fn add_default_fields(&self) -> Result<(), InspectorGuiError> {
        self.gui.check()?;
        if self.defaults.get().is_some() {
            return Err(InspectorGuiError::DefaultFieldsAlreadyAdded);
        }
        self.defaults.set(Some(if self.state.document.borrow().is_none() {
            "before"
        } else {
            "after"
        }));
        Ok(())
    }
    pub fn on_action<F>(&self, element: &str, handler: F) -> Result<(), EditorGuiError>
    where
        F: Fn(&T, &Self, UIActionEvent<'_>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> + 'static,
    {
        let gui = self.clone();
        self.gui
            .on_action(element, move |value, _, action| handler(value.as_ref(), &gui, action))
    }
}

pub(super) struct ComponentGui<T: ComponentEditor> {
    pub value: Rc<T>,
    pub gui: InspectorGui<T>,
}
impl<T: ComponentEditor> InspectorGuiInstance for ComponentGui<T> {
    fn create(&mut self) -> Result<(), crate::EditorSessionError> {
        self.value
            .create_inspector_gui(&self.gui)
            .map_err(crate::EditorSessionError::Callback)
    }
    fn action(&mut self, action: UIActionEvent<'_>) -> Result<(), crate::EditorSessionError> {
        self.gui.gui.dispatch(&mut self.value.clone(), action)
    }
}

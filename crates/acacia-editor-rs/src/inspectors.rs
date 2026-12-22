use crate::{
    EditorContextError, EditorGui,
    gui::{GuiOwner, GuiState, Surface},
};
use acacia_core::Aabb3D;
use acacia_ui_api::UIEvent;
use serde_json::{Value, json};
use std::{cell::Cell, fmt, rc::Rc};

mod gui;
mod property_value;
mod registration;
#[doc(hidden)]
pub use registration::{FieldDrawerAttributeKey, OneFieldDrawerPerAttributeAtThisLevel};
mod registry;
mod target;
mod transport;
pub use gui::{InspectorGui, InspectorGuiError};
pub use property_value::PropertyValue;
pub(crate) use registry::Inspectors;
pub use target::{InspectorTarget, InspectorTargetError, InspectorValue, InspectorWriteValue, ValidationResult};

/// Why reading or writing an inspector field through [`FieldHandle`] failed.
#[derive(Debug)]
pub enum InspectorFieldError {
    MissingAttributeArgument { name: String },
    DecodeArgument(Box<dyn std::error::Error + Send + Sync>),
    EditorContext(EditorContextError),
    DecodeValue(Box<dyn std::error::Error + Send + Sync>),
}

impl fmt::Display for InspectorFieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingAttributeArgument { name } => write!(f, "The drawn attribute has no argument '{name}'"),
            Self::DecodeArgument(error) | Self::DecodeValue(error) => fmt::Display::fmt(error, f),
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for InspectorFieldError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DecodeArgument(error) | Self::DecodeValue(error) => Some(error.as_ref()),
            Self::EditorContext(error) => Some(error),
            Self::MissingAttributeArgument { .. } => None,
        }
    }
}

impl InspectorFieldError {
    fn from_decode_argument(error: serde_json::Error) -> Self {
        Self::DecodeArgument(Box::new(error))
    }

    fn from_decode_value(error: serde_json::Error) -> Self {
        Self::DecodeValue(Box::new(error))
    }
}

impl From<EditorContextError> for InspectorFieldError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

pub trait ComponentEditor: Sized + 'static {
    /// Whether the editor builds its section while several selected nodes
    /// share the component, editing all of them. Without it the section
    /// shows its default rows, read-only, while several nodes are selected.
    /// The declarations ask the type's default value.
    fn supports_multi_edit(&self) -> bool {
        false
    }
    fn on_enable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.add_default_fields()?;
        Ok(())
    }
    fn on_disable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_added(&self, _target: &mut InspectorTarget) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn validate(
        &self,
        _target: &InspectorTarget,
        _changed: &str,
    ) -> Result<ValidationResult, Box<dyn std::error::Error + Send + Sync>> {
        Ok(ValidationResult::Ok)
    }
    fn on_changed(
        &self,
        _target: &mut InspectorTarget,
        _changed: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn frame_bounds(
        &self,
        _target: &InspectorTarget,
    ) -> Result<Option<Aabb3D>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(None)
    }
}

pub trait FieldDrawer: Sized + 'static {
    /// Whether the drawer draws its field while several selected nodes share
    /// it, writing each value to all of them. Without it the field shows its
    /// default row, read-only, while several nodes are selected. The
    /// declarations ask the type's default value.
    fn supports_multi_edit(&self) -> bool {
        false
    }
    fn create_field_gui(
        &mut self,
        _gui: &EditorGui<Self>,
        _field: &FieldHandle,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct FieldHandle {
    nodes: Vec<String>,
    component: String,
    path: String,
    display_name: String,
    arguments: Value,
}
impl FieldHandle {
    /// The primary node the Inspector shows, first in `nodes`.
    pub fn node(&self) -> &str {
        &self.nodes[0]
    }
    /// Every node the Inspector shows, in selection order.
    pub fn nodes(&self) -> &[String] {
        &self.nodes
    }
    pub fn component(&self) -> &str {
        &self.component
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn display_name(&self) -> &str {
        &self.display_name
    }
    pub fn has_argument(&self, name: &str) -> bool {
        self.arguments.get(name).is_some()
    }
    pub fn argument<T: InspectorValue>(&self, name: &str) -> Result<T, InspectorFieldError> {
        let value = self
            .arguments
            .get(name)
            .cloned()
            .ok_or_else(|| InspectorFieldError::MissingAttributeArgument { name: name.to_owned() })?;
        T::from_inspector_json(value).map_err(InspectorFieldError::from_decode_argument)
    }
    fn get_value_for(&self, node: &str) -> Result<PropertyValue, InspectorFieldError> {
        let value = crate::EditorContext::current()?.invoke(
            acacia_editor_protocol::routes::api::EDITOR_SESSION_INSPECTOR_GET_VALUE,
            json!({"node": node, "componentType": self.component, "path": self.path}),
        )?;
        serde_json::from_value(value).map_err(InspectorFieldError::from_decode_value)
    }
    pub fn get_value(&self) -> Result<PropertyValue, InspectorFieldError> {
        self.get_value_for(self.node())
    }
    /// Whether the nodes hold different values of the field. One node never
    /// does.
    pub fn has_multiple_values(&self) -> Result<bool, InspectorFieldError> {
        if self.nodes.len() == 1 {
            return Ok(false);
        }
        let first = self.get_value()?;
        for node in &self.nodes[1..] {
            if self.get_value_for(node)? != first {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// Set the field on every node, as one undo step.
    pub fn set_value(&self, value: PropertyValue) -> Result<(), InspectorFieldError> {
        crate::EditorContext::current()?.invoke(
            acacia_editor_protocol::routes::api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
            json!({"nodes": self.nodes, "componentType": self.component, "path": self.path, "value": value}),
        )?;
        Ok(())
    }
}

#[doc(hidden)]
pub trait InspectorGuiInstance {
    fn create(&mut self) -> Result<(), crate::EditorSessionError>;
    fn action(&mut self, event: &UIEvent) -> Result<(), crate::EditorSessionError>;
}

#[doc(hidden)]
pub trait ComponentInstance {
    fn enable(&self) -> Result<(), crate::EditorSessionError>;
    fn disable(&self) -> Result<(), crate::EditorSessionError>;
    fn run(&self, request: &Value) -> Result<Value, crate::EditorSessionError>;
    fn gui(
        self: Rc<Self>,
        surface: Rc<Surface>,
        state: Rc<GuiState>,
        defaults: Rc<Cell<Option<&'static str>>>,
        nodes: Vec<String>,
    ) -> Box<dyn InspectorGuiInstance>;
}
impl<T: ComponentEditor> ComponentInstance for T {
    fn enable(&self) -> Result<(), crate::EditorSessionError> {
        self.on_enable().map_err(crate::EditorSessionError::Callback)
    }
    fn disable(&self) -> Result<(), crate::EditorSessionError> {
        self.on_disable().map_err(crate::EditorSessionError::Callback)
    }
    fn run(&self, request: &Value) -> Result<Value, crate::EditorSessionError> {
        let mut target = InspectorTarget::new(request["values"].clone())
            .map_err(|_| crate::EditorSessionError::ComponentValuesNotObject)?;
        let changed = request["changed"].as_str().unwrap_or_default();
        let mut refusal = Value::Null;
        let mut bounds = None;
        let hook = request["hook"]
            .as_str()
            .ok_or(crate::EditorSessionError::MissingArgument {
                name: "component editor hook",
            })?;
        match hook {
            "added" => self
                .on_added(&mut target)
                .map_err(crate::EditorSessionError::Callback)?,
            "changed" => self
                .on_changed(&mut target, changed)
                .map_err(crate::EditorSessionError::Callback)?,
            "validate" => {
                if let ValidationResult::Refuse { message, fix } = self
                    .validate(&target, changed)
                    .map_err(crate::EditorSessionError::Callback)?
                {
                    if message.trim().is_empty() {
                        return Err(crate::EditorSessionError::EmptyValidationRefusalMessage);
                    }
                    let fixed = fix.is_some();
                    if let Some(fix) = fix {
                        fix(&mut target).map_err(crate::EditorSessionError::Callback)?;
                    }
                    refusal = json!({"message": message, "fixed": fixed});
                }
            }
            "frameBounds" => {
                bounds = self
                    .frame_bounds(&target)
                    .map_err(crate::EditorSessionError::Callback)?;
            }
            _ => {
                return Err(crate::EditorSessionError::InvalidArgument {
                    name: "component editor hook",
                    value: hook.to_owned(),
                });
            }
        }
        Ok(json!({"edits": target.edits, "refusal": refusal, "frameBounds": bounds}))
    }
    fn gui(
        self: Rc<Self>,
        surface: Rc<Surface>,
        state: Rc<GuiState>,
        defaults: Rc<Cell<Option<&'static str>>>,
        nodes: Vec<String>,
    ) -> Box<dyn InspectorGuiInstance> {
        Box::new(gui::ComponentGui {
            value: self,
            gui: InspectorGui::new(surface, state, defaults, nodes),
        })
    }
}

struct Drawer<T: FieldDrawer> {
    value: T,
    gui: EditorGui<T>,
    field: FieldHandle,
}
impl<T: FieldDrawer> InspectorGuiInstance for Drawer<T> {
    fn create(&mut self) -> Result<(), crate::EditorSessionError> {
        self.value
            .create_field_gui(&self.gui, &self.field)
            .map_err(crate::EditorSessionError::Callback)
    }
    fn action(&mut self, event: &UIEvent) -> Result<(), crate::EditorSessionError> {
        self.gui.dispatch(&mut self.value, event)
    }
}

#[doc(hidden)]
pub fn create_component_editor<T: ComponentEditor + Default>() -> Rc<dyn ComponentInstance> {
    Rc::new(T::default())
}
#[doc(hidden)]
pub fn create_field_drawer<T: FieldDrawer + Default>(
    surface: Rc<Surface>,
    state: Rc<GuiState>,
    field: FieldHandle,
) -> Box<dyn InspectorGuiInstance> {
    Box::new(Drawer {
        value: T::default(),
        gui: EditorGui::for_owner(GuiOwner::Surface(surface), state),
        field,
    })
}

#[doc(hidden)]
pub enum InspectorFactoryKind {
    Component(fn() -> Rc<dyn ComponentInstance>),
    Drawer(fn(Rc<Surface>, Rc<GuiState>, FieldHandle) -> Box<dyn InspectorGuiInstance>),
}
#[doc(hidden)]
pub struct InspectorFactory {
    pub declaration: &'static acacia_script_host::editor::EditorDeclaration,
    pub create: InspectorFactoryKind,
    pub supports_multi_edit: fn() -> bool,
}
#[acacia_script_host::export::linkme::distributed_slice]
#[linkme(crate = acacia_script_host::export::linkme)]
#[doc(hidden)]
pub static EDITOR_INSPECTOR_FACTORIES: [InspectorFactory] = [..];

/// Set `supportsMultiEdit` on the component editors and field drawers of
/// `document` that `admits` lets in. A declaration is static data, while the
/// opt-in is a trait method, so each factory asks a default value of its type.
pub(crate) fn apply_multi_edit_declarations(
    document: &mut acacia_script_manifest::editor::ManagedEditorDeclarations,
    admits: impl Fn(&'static str) -> bool,
) -> Result<(), crate::session::CallbackPanic> {
    for factory in EDITOR_INSPECTOR_FACTORIES
        .iter()
        .filter(|factory| admits(factory.declaration.plugin))
    {
        let supports = crate::session::catch_callback(factory.supports_multi_edit)?;
        match factory.declaration.kind {
            acacia_script_host::editor::EditorDeclarationKind::ComponentEditor(component) => {
                for entry in &mut document.component_editors {
                    if entry.component_type == component.component_type && entry.editor_type == component.editor_type {
                        entry.supports_multi_edit = supports;
                    }
                }
            }
            acacia_script_host::editor::EditorDeclarationKind::FieldDrawer(drawer) => {
                let key = acacia_script_host::inspector_keys::inspector_attribute_key(drawer.attribute);
                for entry in &mut document.field_drawers {
                    if entry.attribute == key && entry.drawer_type == drawer.drawer_type {
                        entry.supports_multi_edit = supports;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

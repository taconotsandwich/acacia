use crate::{
    EditorGui, UiAction,
    gui::{GuiOwner, GuiState, Surface},
};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

mod gui;
mod property_value;
mod registration;
#[doc(hidden)]
pub use registration::{FieldDrawerAttributeKey, OneFieldDrawerPerAttributeAtThisLevel};
mod registry;
mod target;
mod transport;
pub use gui::InspectorGui;
pub use property_value::PropertyValue;
pub(crate) use registry::Inspectors;
pub use target::{InspectorTarget, ValidationResult};

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FrameBounds {
    pub center: [f32; 3],
    pub extents: [f32; 3],
}

pub trait ComponentEditor: Sized + 'static {
    fn on_enable(&self) -> Result<(), String> {
        Ok(())
    }
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), String> {
        gui.add_default_fields()
    }
    fn on_disable(&self) -> Result<(), String> {
        Ok(())
    }
    fn on_added(&self, _target: &mut InspectorTarget) -> Result<(), String> {
        Ok(())
    }
    fn validate(
        &self,
        _target: &InspectorTarget,
        _changed: &str,
    ) -> Result<ValidationResult, String> {
        Ok(ValidationResult::Ok)
    }
    fn on_changed(&self, _target: &mut InspectorTarget, _changed: &str) -> Result<(), String> {
        Ok(())
    }
    fn has_frame_bounds(&self) -> bool {
        false
    }
    fn get_frame_bounds(&self, _target: &InspectorTarget) -> Result<FrameBounds, String> {
        Ok(FrameBounds::default())
    }
}

pub trait FieldDrawer: Sized + 'static {
    fn create_field_gui(
        &mut self,
        _gui: &EditorGui<Self>,
        _field: &FieldHandle,
    ) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct FieldHandle {
    node: String,
    component: String,
    path: String,
    display_name: String,
    arguments: Value,
}
impl FieldHandle {
    pub fn node(&self) -> &str {
        &self.node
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
    pub fn argument<T: serde::de::DeserializeOwned>(&self, name: &str) -> Result<T, String> {
        serde_json::from_value(
            self.arguments
                .get(name)
                .cloned()
                .ok_or_else(|| format!("The drawn attribute has no argument '{name}'"))?,
        )
        .map_err(|error| error.to_string())
    }
    pub fn get_value(&self) -> Result<PropertyValue, String> {
        let value = crate::EditorContext::current()?.invoke(
            acacia_editor_protocol::routes::api::INSPECTION_INSPECTOR_GET_VALUE,
            json!({"node": self.node, "componentType": self.component, "path": self.path}),
        )?;
        serde_json::from_value(value).map_err(|error| error.to_string())
    }
    pub fn set_value(&self, value: PropertyValue) -> Result<(), String> {
        crate::EditorContext::current()?.invoke(acacia_editor_protocol::routes::api::INSPECTION_INSPECTOR_SET_VALUE,
            json!({"node": self.node, "componentType": self.component, "path": self.path, "value": value}))?;
        Ok(())
    }
}

#[doc(hidden)]
pub trait InspectorGuiInstance {
    fn create(&mut self) -> Result<(), String>;
    fn action(&mut self, action: UiAction<'_>) -> Result<(), String>;
}

#[doc(hidden)]
pub trait ComponentInstance {
    fn enable(&self) -> Result<(), String>;
    fn disable(&self) -> Result<(), String>;
    fn run(&self, request: &Value) -> Result<Value, String>;
    fn gui(
        self: Rc<Self>,
        surface: Rc<Surface>,
        state: Rc<GuiState>,
        defaults: Rc<Cell<Option<&'static str>>>,
        node: String,
    ) -> Box<dyn InspectorGuiInstance>;
}
impl<T: ComponentEditor> ComponentInstance for T {
    fn enable(&self) -> Result<(), String> {
        self.on_enable()
    }
    fn disable(&self) -> Result<(), String> {
        self.on_disable()
    }
    fn run(&self, request: &Value) -> Result<Value, String> {
        let mut target = InspectorTarget::new(request["values"].clone())?;
        let changed = request["changed"].as_str().unwrap_or_default();
        let mut refusal = Value::Null;
        let mut bounds = None;
        match request["hook"]
            .as_str()
            .ok_or("Missing component editor hook")?
        {
            "added" => self.on_added(&mut target)?,
            "changed" => self.on_changed(&mut target, changed)?,
            "validate" => {
                if let ValidationResult::Refuse { message, fix } =
                    self.validate(&target, changed)?
                {
                    if message.trim().is_empty() {
                        return Err("A validation refusal needs a message".into());
                    }
                    let fixed = fix.is_some();
                    if let Some(fix) = fix {
                        fix(&mut target)?;
                    }
                    refusal = json!({"message": message, "fixed": fixed});
                }
            }
            "frameBounds" => {
                if self.has_frame_bounds() {
                    bounds = Some(self.get_frame_bounds(&target)?);
                }
            }
            _ => return Err("Unknown component editor hook".into()),
        }
        Ok(json!({"edits": target.edits, "refusal": refusal, "frameBounds": bounds}))
    }
    fn gui(
        self: Rc<Self>,
        surface: Rc<Surface>,
        state: Rc<GuiState>,
        defaults: Rc<Cell<Option<&'static str>>>,
        node: String,
    ) -> Box<dyn InspectorGuiInstance> {
        Box::new(gui::ComponentGui {
            value: self,
            gui: InspectorGui::new(surface, state, defaults, node),
        })
    }
}

struct Drawer<T: FieldDrawer> {
    value: T,
    gui: EditorGui<T>,
    field: FieldHandle,
}
impl<T: FieldDrawer> InspectorGuiInstance for Drawer<T> {
    fn create(&mut self) -> Result<(), String> {
        self.value.create_field_gui(&self.gui, &self.field)
    }
    fn action(&mut self, action: UiAction<'_>) -> Result<(), String> {
        self.gui.dispatch(&mut self.value, action)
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
    pub declaration: &'static acacia_script_rs::editor::EditorDeclaration,
    pub create: InspectorFactoryKind,
}
#[acacia_script_rs::editor::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::editor::linkme)]
#[doc(hidden)]
pub static EDITOR_INSPECTOR_FACTORIES: [InspectorFactory] = [..];

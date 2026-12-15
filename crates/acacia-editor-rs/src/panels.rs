use crate::{
    EditorContext, EditorContextError, EditorGui, EditorSessionError,
    gui::{GuiOwner, GuiState, Surface},
    session::{catch_callback, catch_panic},
};
use acacia_script_rs::editor::EditorDeclaration;
use acacia_ui_api::presentation::UIActionEvent;
use std::{cell::RefCell, fmt, rc::Rc};

mod registry;
mod transport;
pub(crate) use registry::Panels;

pub use acacia_script_manifest::editor::EditorOverlayDeclaration;

/// Why reading or writing a settings field on a [`SettingsPage`] failed.
#[derive(Debug)]
pub enum SettingsPageError {
    EditorContext(EditorContextError),
    InvalidFieldValue,
}

impl fmt::Display for SettingsPageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::InvalidFieldValue => f.write_str("Invalid settings field value"),
        }
    }
}

impl std::error::Error for SettingsPageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::InvalidFieldValue => None,
        }
    }
}

impl From<EditorContextError> for SettingsPageError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

/// Why registering or querying an editor viewport overlay failed.
#[derive(Debug)]
pub enum EditorOverlayError {
    EditorContext(EditorContextError),
    PanelSessionUnavailable,
    InvalidRegistration,
    DuplicateOverlayId { id: String },
}

impl fmt::Display for EditorOverlayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::PanelSessionUnavailable => f.write_str("The Rust panel session is unavailable"),
            Self::InvalidRegistration => f.write_str("Invalid editor overlay registration"),
            Self::DuplicateOverlayId { id } => write!(f, "An overlay with id '{id}' is already registered"),
        }
    }
}

impl std::error::Error for EditorOverlayError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::PanelSessionUnavailable | Self::InvalidRegistration | Self::DuplicateOverlayId { .. } => None,
        }
    }
}

impl From<EditorContextError> for EditorOverlayError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

pub trait EditorOverlay: Sized + 'static {
    fn on_created(&mut self, _viewport: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn create_panel_content(&mut self, _gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn visible(&self) -> bool {
        true
    }
    fn on_will_be_destroyed(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

pub trait SettingsPage: Sized + 'static {
    fn create_gui(&mut self, _gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_deactivate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn get_value(&self, field: &str) -> Result<String, SettingsPageError> {
        let value = EditorContext::current()?.invoke(
            acacia_editor_protocol::routes::api::SETTINGS_SETTINGS_PAGE_VALUE,
            crate::json!({"field": field}),
        )?;
        value
            .as_str()
            .map(str::to_owned)
            .ok_or(SettingsPageError::InvalidFieldValue)
    }
    fn set_value(&mut self, field: &str, value: &str) -> Result<(), SettingsPageError> {
        EditorContext::current()?.invoke(
            acacia_editor_protocol::routes::api::SETTINGS_SETTINGS_PAGE_VALUE,
            crate::json!({"field": field, "value": value}),
        )?;
        Ok(())
    }
}

#[doc(hidden)]
pub trait PanelInstance {
    fn created(&mut self, viewport: &str) -> Result<(), EditorSessionError>;
    fn gui(&mut self, surface: Rc<Surface>, state: Rc<GuiState>) -> Result<(), EditorSessionError>;
    fn visible(&self) -> bool;
    fn leave(&mut self) -> Result<(), EditorSessionError>;
    fn action(&mut self, action: UIActionEvent<'_>) -> Result<(), EditorSessionError>;
    fn clear(&mut self);
}

struct Overlay<T: EditorOverlay> {
    value: T,
    gui: Option<EditorGui<T>>,
}
struct Page<T: SettingsPage> {
    value: T,
    gui: Option<EditorGui<T>>,
}

impl<T: EditorOverlay> PanelInstance for Overlay<T> {
    fn created(&mut self, viewport: &str) -> Result<(), EditorSessionError> {
        self.value.on_created(viewport).map_err(EditorSessionError::Callback)
    }
    fn gui(&mut self, surface: Rc<Surface>, state: Rc<GuiState>) -> Result<(), EditorSessionError> {
        let gui = EditorGui::for_owner(GuiOwner::Surface(surface), state);
        self.gui = Some(gui.clone());
        self.value
            .create_panel_content(&gui)
            .map_err(EditorSessionError::Callback)
    }
    fn visible(&self) -> bool {
        self.value.visible()
    }
    fn leave(&mut self) -> Result<(), EditorSessionError> {
        self.value.on_will_be_destroyed().map_err(EditorSessionError::Callback)
    }
    fn action(&mut self, action: UIActionEvent<'_>) -> Result<(), EditorSessionError> {
        self.gui
            .as_ref()
            .ok_or(EditorSessionError::PanelNoGui { kind: "overlay" })?
            .dispatch(&mut self.value, action)
    }
    fn clear(&mut self) {
        self.gui = None;
    }
}
impl<T: SettingsPage> PanelInstance for Page<T> {
    fn created(&mut self, _: &str) -> Result<(), EditorSessionError> {
        Ok(())
    }
    fn gui(&mut self, surface: Rc<Surface>, state: Rc<GuiState>) -> Result<(), EditorSessionError> {
        let gui = EditorGui::for_owner(GuiOwner::Surface(surface), state);
        self.gui = Some(gui.clone());
        self.value.create_gui(&gui).map_err(EditorSessionError::Callback)
    }
    fn visible(&self) -> bool {
        true
    }
    fn leave(&mut self) -> Result<(), EditorSessionError> {
        self.value.on_deactivate().map_err(EditorSessionError::Callback)
    }
    fn action(&mut self, action: UIActionEvent<'_>) -> Result<(), EditorSessionError> {
        self.gui
            .as_ref()
            .ok_or(EditorSessionError::PanelNoGui { kind: "settings page" })?
            .dispatch(&mut self.value, action)
    }
    fn clear(&mut self) {
        self.gui = None;
    }
}

#[doc(hidden)]
pub fn create_overlay<T: EditorOverlay + Default>() -> Box<dyn PanelInstance> {
    overlay(T::default())
}
fn overlay<T: EditorOverlay>(value: T) -> Box<dyn PanelInstance> {
    Box::new(Overlay { value, gui: None })
}
#[doc(hidden)]
pub fn create_settings_page<T: SettingsPage + Default>() -> Box<dyn PanelInstance> {
    Box::new(Page {
        value: T::default(),
        gui: None,
    })
}
#[doc(hidden)]
pub struct PanelFactory {
    pub declaration: &'static EditorDeclaration,
    pub create: fn() -> Box<dyn PanelInstance>,
}
#[acacia_script_rs::__private::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::__private::linkme)]
#[doc(hidden)]
pub static EDITOR_PANEL_FACTORIES: [PanelFactory] = [..];

pub struct EditorOverlayRegistry;
impl EditorOverlayRegistry {
    pub fn register<T: EditorOverlay>(
        descriptor: EditorOverlayDeclaration,
        factory: impl Fn() -> T + 'static,
    ) -> Result<(), EditorOverlayError> {
        EditorContext::current()?
            .panels()?
            .register(descriptor, Rc::new(move || overlay(factory())))
    }
    pub fn get_registered_overlays() -> Result<Vec<EditorOverlayDeclaration>, EditorOverlayError> {
        Ok(EditorContext::current()?.panels()?.registered())
    }
}

#[derive(Debug)]
pub(super) struct PanelOpenError {
    primary: EditorSessionError,
    cleanup: Vec<String>,
}

impl fmt::Display for PanelOpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.primary)?;
        for failure in &self.cleanup {
            write!(f, "\n{failure}")?;
        }
        Ok(())
    }
}

impl std::error::Error for PanelOpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.primary)
    }
}

impl From<EditorSessionError> for PanelOpenError {
    fn from(primary: EditorSessionError) -> Self {
        Self {
            primary,
            cleanup: Vec::new(),
        }
    }
}

impl From<crate::session::CallbackPanic> for PanelOpenError {
    fn from(panic: crate::session::CallbackPanic) -> Self {
        Self::from(EditorSessionError::from(panic))
    }
}

fn panel_target_id(target: &crate::native::GuiTarget) -> String {
    match target {
        crate::native::GuiTarget::Window { id } | crate::native::GuiTarget::Overlay { id, .. } => id.clone(),
        crate::native::GuiTarget::SettingsPage { path } => path.clone(),
        crate::native::GuiTarget::Inspector { section } => section.clone(),
    }
}

pub(super) type Code = Rc<RefCell<Box<dyn PanelInstance>>>;
pub(super) struct LivePanel {
    surface: Rc<Surface>,
    gui: Rc<GuiState>,
    code: Code,
}
impl LivePanel {
    fn new(context: EditorContext, target: crate::native::GuiTarget, code: Code) -> Result<Rc<Self>, PanelOpenError> {
        let panel = Rc::new(Self {
            surface: Surface::new(context, target)?,
            gui: Rc::default(),
            code,
        });
        let result = panel.invoke(|code| code.gui(panel.surface.clone(), panel.gui.clone()));
        if let Err(primary) = result {
            let mut cleanup = panel.retire();
            cleanup.extend(catch_callback(|| drop(panel)).err().map(|panic| panic.0));
            return Err(PanelOpenError { primary, cleanup });
        }
        Ok(panel)
    }
    fn invoke<R>(
        &self,
        callback: impl FnOnce(&mut dyn PanelInstance) -> Result<R, EditorSessionError>,
    ) -> Result<R, EditorSessionError> {
        let mut code = self
            .code
            .try_borrow_mut()
            .map_err(|_| EditorSessionError::CallbackReentered {
                kind: "editor panel",
                id: panel_target_id(&self.surface.target),
            })?;
        catch_panic(|| callback(code.as_mut()), EditorSessionError::CallbackPanicked)
    }
    fn retire(&self) -> Vec<String> {
        let mut errors: Vec<_> = self
            .invoke(|code| code.leave())
            .err()
            .map(|error| error.to_string())
            .into_iter()
            .collect();
        self.surface.active.set(false);
        errors.extend(self.gui.clear());
        errors.extend(
            self.invoke(|code| {
                code.clear();
                Ok(())
            })
            .err()
            .map(|error| error.to_string()),
        );
        errors
    }
    fn snapshot(&self) -> serde_json::Value {
        crate::json!({"instance": self.surface.instance, "document": *self.gui.document.borrow(), "repaints": self.surface.repaints.get()})
    }
}

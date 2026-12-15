use crate::session::catch_callback;
use crate::{
    EditorContext, EditorContextError, EditorSessionError,
    gui::{EditorGui, GuiState},
};
use acacia_script_manifest::editor::DeclarationError;
use acacia_ui_api::presentation::UIActionEvent;
use serde_json::{Value, json};
use std::{
    cell::{Cell, Ref, RefCell, RefMut},
    fmt,
    rc::Rc,
    time::Duration,
};

mod lifecycle;
mod registry;
mod transport;
pub(crate) use registry::Windows;

pub use acacia_script_manifest::editor::{EditorWindowDeclaration, EditorWindowInstances};

/// Why a window handle, property, registry, or open operation failed.
#[derive(Debug)]
pub enum EditorWindowError {
    EditorContext(EditorContextError),
    SessionUnavailable,
    SessionRetiring,
    Retired,
    NonPositiveUpdateInterval,
    PropertiesAlreadyEditing,
    PropertiesAlreadyBorrowed,
    TooManyRepaintRequests,
    InvalidDeclaration(DeclarationError),
    DuplicateWindowId { id: String },
    AmbiguousRegistration,
    Open(EditorSessionError),
}

impl fmt::Display for EditorWindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::SessionUnavailable => f.write_str("The Rust window session is unavailable"),
            Self::SessionRetiring => f.write_str("The Rust window session is retiring"),
            Self::Retired => f.write_str("The Rust editor window has retired"),
            Self::NonPositiveUpdateInterval => f.write_str("Window update intervals must be positive"),
            Self::PropertiesAlreadyEditing => f.write_str("The window properties are already being edited"),
            Self::PropertiesAlreadyBorrowed => f.write_str("The window properties are already borrowed"),
            Self::TooManyRepaintRequests => f.write_str("Too many repaint requests"),
            Self::InvalidDeclaration(error) => fmt::Display::fmt(error, f),
            Self::DuplicateWindowId { id } => write!(f, "Editor window '{id}' is already registered or open"),
            Self::AmbiguousRegistration => f.write_str("An editor window type must have exactly one registration"),
            Self::Open(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for EditorWindowError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::InvalidDeclaration(error) => Some(error),
            Self::Open(error) => Some(error),
            Self::SessionUnavailable
            | Self::SessionRetiring
            | Self::Retired
            | Self::NonPositiveUpdateInterval
            | Self::PropertiesAlreadyEditing
            | Self::PropertiesAlreadyBorrowed
            | Self::TooManyRepaintRequests
            | Self::DuplicateWindowId { .. }
            | Self::AmbiguousRegistration => None,
        }
    }
}

impl From<EditorContextError> for EditorWindowError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl From<DeclarationError> for EditorWindowError {
    fn from(error: DeclarationError) -> Self {
        Self::InvalidDeclaration(error)
    }
}

#[derive(Clone, Debug)]
pub struct WindowProperties {
    pub title: String,
    pub min_size: [f32; 2],
    pub max_size: [f32; 2],
    pub has_unsaved_changes: bool,
    update_interval: Duration,
}

impl Default for WindowProperties {
    fn default() -> Self {
        Self {
            title: String::new(),
            min_size: [240.0, 120.0],
            max_size: [f32::INFINITY; 2],
            has_unsaved_changes: false,
            update_interval: Duration::from_millis(100),
        }
    }
}
impl WindowProperties {
    pub fn update_interval(&self) -> Duration {
        self.update_interval
    }
    pub fn set_update_interval(&mut self, interval: Duration) -> Result<(), EditorWindowError> {
        if interval.is_zero() {
            return Err(EditorWindowError::NonPositiveUpdateInterval);
        }
        self.update_interval = interval;
        Ok(())
    }
}

pub trait EditorWindow: Sized + 'static {
    #[doc(hidden)]
    const HAS_UPDATE: bool = false;
    fn on_enable(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn create_gui(&mut self, _gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_disable(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_focus(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_lost_focus(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_selection_changed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_hierarchy_changed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_project_changed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_became_visible(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_became_invisible(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    /// The asset browser opened an asset this window declares in `opens`:
    /// its id and its project-relative path. A window opened for the asset
    /// has run `create_gui`, but its document is not mounted yet.
    fn on_asset_opened(
        &mut self,
        _window: &WindowHandle,
        _asset: &str,
        _path: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn save_changes_message(&self) -> String {
        "Save your changes before closing?".into()
    }
    fn save_changes(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window.properties_mut()?.has_unsaved_changes = false;
        Ok(())
    }
    fn discard_changes(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window.properties_mut()?.has_unsaved_changes = false;
        Ok(())
    }
    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    #[doc(hidden)]
    fn capture_fields(&mut self) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(crate::window_state::capture_window(|_, _| Ok(()))?)
    }
    #[doc(hidden)]
    fn restore_fields(&mut self, fields: &[u8]) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(crate::window_state::restore_window(self, fields, &[], |_, _, _, _| {
            Ok(())
        })?)
    }
}

pub trait DeclaredEditorWindow: EditorWindow + Default {
    const ID: &'static str;
}

#[derive(Clone)]
pub struct WindowHandle(Rc<Handle>);
struct Handle {
    id: String,
    instance: u64,
    active: Cell<bool>,
    context: EditorContext,
    properties: RefCell<WindowProperties>,
    repaints: Cell<u64>,
    close_requested: Cell<bool>,
}
impl WindowHandle {
    pub fn id(&self) -> &str {
        &self.0.id
    }
    pub fn instance(&self) -> u64 {
        self.0.instance
    }
    pub(crate) fn check(&self) -> Result<(), EditorWindowError> {
        self.0.context.check_active()?;
        if !self.0.active.get() {
            return Err(EditorWindowError::Retired);
        }
        Ok(())
    }
    pub fn properties(&self) -> Result<Ref<'_, WindowProperties>, EditorWindowError> {
        self.check()?;
        self.0
            .properties
            .try_borrow()
            .map_err(|_| EditorWindowError::PropertiesAlreadyEditing)
    }
    pub fn properties_mut(&self) -> Result<RefMut<'_, WindowProperties>, EditorWindowError> {
        self.check()?;
        self.0
            .properties
            .try_borrow_mut()
            .map_err(|_| EditorWindowError::PropertiesAlreadyBorrowed)
    }
    pub fn repaint(&self) -> Result<(), EditorWindowError> {
        self.check()?;
        self.0.repaints.set(
            self.0
                .repaints
                .get()
                .checked_add(1)
                .ok_or(EditorWindowError::TooManyRepaintRequests)?,
        );
        Ok(())
    }
    pub fn close(&self) -> Result<(), EditorWindowError> {
        self.check()?;
        self.0.close_requested.set(true);
        self.0.context.windows()?.flush();
        Ok(())
    }
}

#[doc(hidden)]
pub trait WindowInstance {
    fn invoke(&mut self, callback: &str) -> Result<(), crate::EditorSessionError>;
    fn asset_opened(&mut self, asset: &str, path: &str) -> Result<(), crate::EditorSessionError>;
    fn action(&mut self, action: UIActionEvent<'_>) -> Result<(), crate::EditorSessionError>;
    fn capture(&mut self) -> Result<Vec<u8>, crate::EditorSessionError>;
    fn restore(&mut self, value: &[u8]) -> Result<(), crate::EditorSessionError>;
    fn close_message(&self) -> String;
}

struct Instance<T: EditorWindow> {
    value: T,
    gui: EditorGui<T>,
}

impl<T: EditorWindow> WindowInstance for Instance<T> {
    fn invoke(&mut self, callback: &str) -> Result<(), crate::EditorSessionError> {
        let window = self.gui.window();
        let result = match callback {
            "enable" => self.value.on_enable(window),
            "gui" => self.value.create_gui(&self.gui),
            "disable" => self.value.on_disable(window),
            "update" => self.value.on_update(window),
            "focus" => self.value.on_focus(window),
            "lostFocus" => self.value.on_lost_focus(window),
            "selection" => self.value.on_selection_changed(window),
            "hierarchy" => self.value.on_hierarchy_changed(window),
            "project" => self.value.on_project_changed(window),
            "visible" => self.value.on_became_visible(window),
            "invisible" => self.value.on_became_invisible(window),
            "save" => self.value.save_changes(window),
            "discard" => self.value.discard_changes(window),
            "closed" => self.value.on_closed(window),
            _ => {
                return Err(crate::EditorSessionError::InvalidArgument {
                    name: "editor window callback",
                    value: callback.to_owned(),
                });
            }
        };
        result.map_err(crate::EditorSessionError::Callback)
    }
    fn asset_opened(&mut self, asset: &str, path: &str) -> Result<(), crate::EditorSessionError> {
        self.value
            .on_asset_opened(self.gui.window(), asset, path)
            .map_err(crate::EditorSessionError::Callback)
    }
    fn action(&mut self, action: UIActionEvent<'_>) -> Result<(), crate::EditorSessionError> {
        self.gui.dispatch(&mut self.value, action)
    }
    fn capture(&mut self) -> Result<Vec<u8>, crate::EditorSessionError> {
        self.value.capture_fields().map_err(crate::EditorSessionError::Callback)
    }
    fn restore(&mut self, value: &[u8]) -> Result<(), crate::EditorSessionError> {
        self.value
            .restore_fields(value)
            .map_err(crate::EditorSessionError::Callback)
    }
    fn close_message(&self) -> String {
        self.value.save_changes_message()
    }
}

#[doc(hidden)]
pub fn create_window<T: EditorWindow + Default>(window: WindowHandle, gui: Rc<GuiState>) -> Box<dyn WindowInstance> {
    instance(T::default(), window, gui)
}

fn instance<T: EditorWindow>(value: T, window: WindowHandle, gui: Rc<GuiState>) -> Box<dyn WindowInstance> {
    Box::new(Instance {
        value,
        gui: EditorGui::new(window, gui),
    })
}

#[doc(hidden)]
pub struct WindowFactory {
    pub id: &'static str,
    pub plugin: &'static str,
    pub type_name: &'static str,
    pub has_update: bool,
    pub type_id: fn() -> std::any::TypeId,
    pub create: fn(WindowHandle, Rc<GuiState>) -> Box<dyn WindowInstance>,
}
#[acacia_script_rs::__private::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::__private::linkme)]
#[doc(hidden)]
pub static EDITOR_WINDOW_FACTORIES: [WindowFactory] = [..];

pub struct EditorWindows;
impl EditorWindows {
    pub fn open<T: EditorWindow>() -> Result<WindowHandle, EditorWindowError> {
        let windows = EditorContext::current()?.windows()?;
        if let Some(window) = windows.find_type::<T>() {
            return Ok(window);
        }
        windows
            .open(&windows.declaration::<T>()?, false)
            .map_err(EditorWindowError::Open)
    }
    pub fn open_new<T: EditorWindow>() -> Result<WindowHandle, EditorWindowError> {
        let windows = EditorContext::current()?.windows()?;
        windows
            .open(&windows.declaration::<T>()?, true)
            .map_err(EditorWindowError::Open)
    }
    pub fn try_find<T: EditorWindow>() -> Result<Option<WindowHandle>, EditorWindowError> {
        Ok(EditorContext::current()?.windows()?.find_type::<T>())
    }
}

pub struct EditorWindowRegistry;
impl EditorWindowRegistry {
    pub fn register<T: EditorWindow>(
        descriptor: EditorWindowDeclaration,
        factory: impl Fn() -> T + 'static,
    ) -> Result<(), EditorWindowError> {
        EditorContext::current()?.windows()?.register(
            descriptor,
            std::any::TypeId::of::<T>(),
            T::HAS_UPDATE,
            Rc::new(move |window, gui| instance(factory(), window, gui)),
        )
    }
    pub fn get_registered_windows() -> Result<Vec<EditorWindowDeclaration>, EditorWindowError> {
        Ok(EditorContext::current()?.windows()?.registered())
    }
    pub fn get_open_windows() -> Result<Vec<String>, EditorWindowError> {
        Ok(EditorContext::current()?.windows()?.ids())
    }
    pub fn close(id: &str) -> Result<(), EditorWindowError> {
        if let Some(window) = EditorContext::current()?.windows()?.get(id) {
            window.handle.close()?;
        }
        Ok(())
    }
}

pub(crate) fn dispatch(route: &str, arguments: &Value) -> Option<Result<Value, EditorContextError>> {
    use acacia_editor_protocol::routes::api;
    let map_window = |error: EditorWindowError| match error {
        EditorWindowError::EditorContext(error) => error,
        EditorWindowError::SessionUnavailable | EditorWindowError::SessionRetiring => {
            EditorContextError::WindowSessionUnavailable
        }
        EditorWindowError::Retired => EditorContextError::WindowRetired,
        other => EditorContextError::HostRejected(other.to_string()),
    };
    Some(match route {
        api::WINDOWS_EDITOR_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS => EditorWindowRegistry::get_registered_windows()
            .map_err(map_window)
            .and_then(|value| serde_json::to_value(value).map_err(EditorContextError::EncodeResponse)),
        api::WINDOWS_EDITOR_WINDOW_REGISTRY_GET_OPEN_WINDOWS => EditorWindowRegistry::get_open_windows()
            .map_err(map_window)
            .map(|value| json!(value)),
        api::WINDOWS_EDITOR_WINDOW_REGISTRY_CLOSE => arguments["id"]
            .as_str()
            .ok_or(EditorContextError::MissingWindowId)
            .and_then(|id| EditorWindowRegistry::close(id).map_err(map_window))
            .map(|()| Value::Null),
        _ => return None,
    })
}

use crate::{
    EditorContext, EditorGui,
    gui::{GuiOwner, GuiState, Surface},
    session::catch_callback,
};
use acacia_script_rs::editor::EditorDeclaration;
use acacia_ui_api::presentation::UiActionEvent;
use std::{cell::RefCell, rc::Rc};

mod registry;
mod transport;
pub(crate) use registry::Panels;

pub use acacia_script_manifest::editor::EditorOverlayDeclaration;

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
    fn get_value(&self, field: &str) -> Result<String, String> {
        let value = EditorContext::current()?.invoke(
            acacia_editor_protocol::routes::api::SETTINGS_SETTINGS_PAGE_VALUE,
            crate::json!({"field": field}),
        )?;
        value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "Invalid settings field value".into())
    }
    fn set_value(&mut self, field: &str, value: &str) -> Result<(), String> {
        EditorContext::current()?.invoke(
            acacia_editor_protocol::routes::api::SETTINGS_SETTINGS_PAGE_VALUE,
            crate::json!({"field": field, "value": value}),
        )?;
        Ok(())
    }
}

#[doc(hidden)]
pub trait PanelInstance {
    fn created(&mut self, viewport: &str) -> Result<(), String>;
    fn gui(&mut self, surface: Rc<Surface>, state: Rc<GuiState>) -> Result<(), String>;
    fn visible(&self) -> bool;
    fn leave(&mut self) -> Result<(), String>;
    fn action(&mut self, action: UiActionEvent<'_>) -> Result<(), String>;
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
    fn created(&mut self, viewport: &str) -> Result<(), String> {
        self.value.on_created(viewport).map_err(|error| error.to_string())
    }
    fn gui(&mut self, surface: Rc<Surface>, state: Rc<GuiState>) -> Result<(), String> {
        let gui = EditorGui::for_owner(GuiOwner::Surface(surface), state);
        self.gui = Some(gui.clone());
        self.value
            .create_panel_content(&gui)
            .map_err(|error| error.to_string())
    }
    fn visible(&self) -> bool {
        self.value.visible()
    }
    fn leave(&mut self) -> Result<(), String> {
        self.value.on_will_be_destroyed().map_err(|error| error.to_string())
    }
    fn action(&mut self, action: UiActionEvent<'_>) -> Result<(), String> {
        self.gui
            .as_ref()
            .ok_or("The overlay has no GUI")?
            .dispatch(&mut self.value, action)
    }
    fn clear(&mut self) {
        self.gui = None;
    }
}
impl<T: SettingsPage> PanelInstance for Page<T> {
    fn created(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn gui(&mut self, surface: Rc<Surface>, state: Rc<GuiState>) -> Result<(), String> {
        let gui = EditorGui::for_owner(GuiOwner::Surface(surface), state);
        self.gui = Some(gui.clone());
        self.value.create_gui(&gui).map_err(|error| error.to_string())
    }
    fn visible(&self) -> bool {
        true
    }
    fn leave(&mut self) -> Result<(), String> {
        self.value.on_deactivate().map_err(|error| error.to_string())
    }
    fn action(&mut self, action: UiActionEvent<'_>) -> Result<(), String> {
        self.gui
            .as_ref()
            .ok_or("The settings page has no GUI")?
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
    ) -> Result<(), String> {
        EditorContext::current()?
            .panels()?
            .register(descriptor, Rc::new(move || overlay(factory())))
    }
    pub fn get_registered_overlays() -> Result<Vec<EditorOverlayDeclaration>, String> {
        Ok(EditorContext::current()?.panels()?.registered())
    }
}

pub(super) type Code = Rc<RefCell<Box<dyn PanelInstance>>>;
pub(super) struct LivePanel {
    surface: Rc<Surface>,
    gui: Rc<GuiState>,
    code: Code,
}
impl LivePanel {
    fn new(context: EditorContext, target: crate::native::GuiTarget, code: Code) -> Result<Rc<Self>, String> {
        let panel = Rc::new(Self {
            surface: Surface::new(context, target)?,
            gui: Rc::default(),
            code,
        });
        let result = panel.invoke(|code| code.gui(panel.surface.clone(), panel.gui.clone()));
        if let Err(error) = result {
            let mut cleanup = panel.retire();
            cleanup.extend(
                catch_callback(|| {
                    drop(panel);
                    Ok(())
                })
                .err(),
            );
            return Err(std::iter::once(error).chain(cleanup).collect::<Vec<_>>().join("\n"));
        }
        Ok(panel)
    }
    fn invoke<R>(&self, callback: impl FnOnce(&mut dyn PanelInstance) -> Result<R, String>) -> Result<R, String> {
        let mut code = self
            .code
            .try_borrow_mut()
            .map_err(|_| "This editor panel callback is already running")?;
        catch_callback(|| callback(code.as_mut()))
    }
    fn retire(&self) -> Vec<String> {
        let mut errors: Vec<_> = self.invoke(|code| code.leave()).err().into_iter().collect();
        self.surface.active.set(false);
        errors.extend(self.gui.clear());
        errors.extend(
            self.invoke(|code| {
                code.clear();
                Ok(())
            })
            .err(),
        );
        errors
    }
    fn snapshot(&self) -> serde_json::Value {
        crate::json!({"instance": self.surface.instance, "document": *self.gui.document.borrow(), "repaints": self.surface.repaints.get()})
    }
}

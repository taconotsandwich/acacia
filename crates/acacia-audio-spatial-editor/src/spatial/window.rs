//! The spatial audio window: the hub that starts the documents spatial audio
//! is authored in, and the deck that shows the one it opened.

use acacia_editor_rs::{EditorGui, EditorWindow, WindowHandle, editor_window};

use acacia_audio_session_editor::document::{DocumentDeck, create_asset, host};

use super::{
    diagnostics::{diagnose_open_world, format_diagnostics},
    material::material_template,
    reflect::{REFLECT_NAME, REFLECT_PATH, reflect_template},
};

acacia_editor_rs::package_asset!("spatial/spatial.html");

const HOME: &str = "package://acacia-audio/spatial/spatial.html";
const NEW_NAME: &str = "spatial-new-name";
const NEW_MATERIAL: &str = "spatial-new-material";
const OPEN_REFLECTIONS: &str = "spatial-reflections";
const CHECK_WORLD: &str = "spatial-check";
const DIAGNOSTICS: &str = "spatial-diagnostics";
const STATUS: &str = "spatial-status";

#[derive(Default)]
pub struct SpatialWindow {
    gui: Option<EditorGui<Self>>,
    deck: DocumentDeck,
    new_name: String,
}

#[editor_window(
    id = "acacia-audio.spatial",
    title = "Spatial Audio",
    category = "Audio",
    opens = [("acacia.audio.audioreflectsettings", "acaciadata", 0)]
)]
impl EditorWindow for SpatialWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(HOME)?;
        self.deck.attach(gui, Some(HOME), |window| &mut window.deck)?;
        DocumentDeck::bind_text(gui, NEW_NAME, |window, text| window.new_name = text)?;
        DocumentDeck::on_hub_button(gui, NEW_MATERIAL, STATUS, |window, gui| {
            let name = window.new_name.trim().to_string();
            let template = material_template(&name);
            window
                .deck
                .create_and_open(gui, &name, &template, "New Surface Material")?;
            Ok(())
        })?;
        DocumentDeck::on_hub_button(gui, OPEN_REFLECTIONS, STATUS, |window, gui| {
            let (id, path) = match host::asset_at_path(REFLECT_PATH)? {
                Some(asset) => (asset.id, asset.path),
                None => create_asset(REFLECT_NAME, &reflect_template(), "New Reflection Settings")?,
            };
            window.deck.open_asset(gui, &id, &path)?;
            Ok(())
        })?;
        DocumentDeck::on_hub_button(gui, CHECK_WORLD, DIAGNOSTICS, |_window, gui| {
            let report = format_diagnostics(&diagnose_open_world()?);
            let Some(presentation) = gui.presentation()? else {
                return Ok(());
            };
            if let Some(element) = presentation.find_element(DIAGNOSTICS)? {
                presentation.set_text(element, &report)?;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn on_asset_opened(
        &mut self,
        _window: &WindowHandle,
        asset: &str,
        path: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.deck
            .open_asset_for(self.gui.as_ref(), "The spatial window has no GUI", asset, path)?;
        Ok(())
    }

    fn on_update(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let Some(gui) = self.gui.clone() {
            self.deck.update(&gui, window)?;
        }
        Ok(())
    }

    fn save_changes(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.deck.save_and_mark(window)?;
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.deck.detach()?;
        Ok(())
    }
}

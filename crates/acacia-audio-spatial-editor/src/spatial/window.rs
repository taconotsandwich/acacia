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
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        self.gui = Some(gui.clone());
        gui.load(HOME)?;
        self.deck
            .attach(gui, Some(HOME), |window| &mut window.deck)
            .map_err(|error| error.to_string())?;
        DocumentDeck::bind_text(gui, NEW_NAME, |window, text| window.new_name = text)
            .map_err(|error| error.to_string())?;
        DocumentDeck::on_hub_button(gui, NEW_MATERIAL, STATUS, |window, gui| {
            let name = window.new_name.trim().to_string();
            let template = material_template(&name);
            window
                .deck
                .create_and_open(gui, &name, &template, "New Surface Material")
        })
        .map_err(|error| error.to_string())?;
        DocumentDeck::on_hub_button(gui, OPEN_REFLECTIONS, STATUS, |window, gui| {
            let (id, path) = match host::asset_at_path(REFLECT_PATH)? {
                Some(asset) => (asset.id, asset.path),
                None => create_asset(REFLECT_NAME, &reflect_template(), "New Reflection Settings")?,
            };
            window.deck.open_asset(gui, &id, &path)
        })
        .map_err(|error| error.to_string())?;
        DocumentDeck::on_hub_button(gui, CHECK_WORLD, DIAGNOSTICS, |_window, gui| {
            let report = format_diagnostics(&diagnose_open_world().map_err(|error| error.to_string())?);
            let Some(presentation) = gui.presentation()? else {
                return Ok(());
            };
            if let Some(element) = presentation.find_element(DIAGNOSTICS)? {
                presentation.set_text(element, &report)?;
            }
            Ok::<_, String>(())
        })
        .map_err(|error| error.to_string())
    }

    fn on_asset_opened(&mut self, _window: &WindowHandle, asset: &str, path: &str) -> Result<(), String> {
        self.deck
            .open_asset_for(self.gui.as_ref(), "The spatial window has no GUI", asset, path)
            .map_err(|error| error.to_string())
    }

    fn on_update(&mut self, window: &WindowHandle) -> Result<(), String> {
        if let Some(gui) = self.gui.clone() {
            self.deck.update(&gui, window).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn save_changes(&mut self, window: &WindowHandle) -> Result<(), String> {
        self.deck.save_and_mark(window).map_err(|error| error.to_string())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), String> {
        self.deck.detach().map_err(|error| error.to_string())
    }
}

//! The spatial audio window: the hub that starts the documents spatial audio
//! is authored in, and the deck that shows the one it opened.

use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{EditorGui, EditorWindow, WindowHandle, editor_window};

use acacia_audio_session_editor::document::{DocumentDeck, action_text, create_asset, host};

use super::{
    material::material_template,
    reflect::{REFLECT_NAME, REFLECT_PATH, reflect_template},
};

acacia_editor_rs::package_asset!("spatial/spatial.html");

const HOME: &str = "package://acacia-audio/spatial/spatial.html";
const NEW_NAME: &str = "spatial-new-name";
const NEW_MATERIAL: &str = "spatial-new-material";
const OPEN_REFLECTIONS: &str = "spatial-reflections";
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
            .attach(gui, Some(HOME), |window| &mut window.deck)?;
        gui.on_action(NEW_NAME, |window, _, action| {
            if let Some(text) = action_text(&action)? {
                window.new_name = text;
            }
            Ok(())
        })?;
        hub_button(gui, NEW_MATERIAL, |window, gui| {
            let name = window.new_name.trim().to_string();
            let template = material_template(&name);
            let (id, path) = create_asset(&name, &template, "New Surface Material")?;
            window.deck.open_asset(gui, &id, &path)
        })?;
        hub_button(gui, OPEN_REFLECTIONS, |window, gui| {
            let (id, path) = match host::asset_at_path(REFLECT_PATH)? {
                Some(asset) => (asset.id, asset.path),
                None => create_asset(REFLECT_NAME, &reflect_template(), "New Reflection Settings")?,
            };
            window.deck.open_asset(gui, &id, &path)
        })
    }

    fn on_asset_opened(
        &mut self,
        _window: &WindowHandle,
        asset: &str,
        path: &str,
    ) -> Result<(), String> {
        let gui = self.gui.clone().ok_or("The spatial window has no GUI")?;
        self.deck.open_asset(&gui, asset, path)
    }

    fn on_update(&mut self, window: &WindowHandle) -> Result<(), String> {
        if let Some(gui) = self.gui.clone() {
            self.deck.update(&gui, window);
        }
        Ok(())
    }

    fn save_changes(&mut self, window: &WindowHandle) -> Result<(), String> {
        self.deck.save_changes()?;
        window.properties_mut()?.has_unsaved_changes = self.deck.is_dirty();
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), String> {
        self.deck.detach()
    }
}

/// A hub button whose failure shows in the hub's status line.
fn hub_button(
    gui: &EditorGui<SpatialWindow>,
    id: &str,
    run: fn(&mut SpatialWindow, &EditorGui<SpatialWindow>) -> Result<(), String>,
) -> Result<(), String> {
    gui.on_action(id, move |window, gui, action| {
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        let message = run(window, gui).err().unwrap_or_default();
        let presentation = gui.presentation()?;
        if let Some(status) = presentation.find_element(STATUS)? {
            presentation.set_text(status, &message)?;
        }
        Ok(())
    })
}

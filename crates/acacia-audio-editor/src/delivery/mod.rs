//! Bank and media delivery.

mod banks;
mod conversion;

pub use banks::AudioBanksWindow;

use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{EditorGui, EditorWindow, WindowHandle, editor_window};

use crate::document::{DocumentDeck, action_text, create_asset};

acacia_editor_rs::package_asset!("delivery/delivery.html");

const HOME: &str = "package://acacia-audio/delivery/delivery.html";
const NEW_NAME: &str = "delivery-new-name";
const STATUS: &str = "delivery-status";

/// Creates the documents a project delivers with, and shows the one it created.
#[derive(Default)]
pub struct AudioDeliveryWindow {
    gui: Option<EditorGui<Self>>,
    deck: DocumentDeck,
    new_name: String,
}

#[editor_window(
    id = "acacia-audio.delivery",
    title = "Audio Delivery",
    category = "Audio"
)]
impl EditorWindow for AudioDeliveryWindow {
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
        create_button(
            gui,
            "delivery-new-profile",
            "New Conversion Profile",
            conversion::conversion_template,
        )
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

/// A button that creates a document from the name field and opens it.
fn create_button(
    gui: &EditorGui<AudioDeliveryWindow>,
    id: &str,
    label: &'static str,
    template: fn(&str) -> String,
) -> Result<(), String> {
    gui.on_action(id, move |window, gui, action| {
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        let name = window.new_name.trim().to_owned();
        let created = create_asset(&name, &template(&name), label)
            .and_then(|(id, path)| window.deck.open_asset(gui, &id, &path));
        let presentation = gui.presentation()?;
        if let Some(status) = presentation.find_element(STATUS)? {
            presentation.set_text(status, &created.err().unwrap_or_default())?;
        }
        Ok(())
    })
}

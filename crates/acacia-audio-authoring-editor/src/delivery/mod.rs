//! Bank and media delivery.

mod banks;
mod conversion;
mod dialogue;
mod language;
mod output;

pub use banks::AudioBanksWindow;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    conversion::register_audio_panel(registry);
    dialogue::register_audio_panel(registry);
    language::register_audio_panel(registry);
    language::register_document_check(registry);
    output::register_audio_panel(registry);
}

use std::fmt;

use acacia_audio::AudioError;
use acacia_editor_rs::{EditorGui, EditorWindow, WindowHandle, editor_window};

use acacia_audio_session_editor::document::{Diagnostic, DocumentDeck};

/// Failure when validating a newly generated delivery document template.
#[derive(Debug)]
pub enum DeliveryTemplateError {
    Validation(Diagnostic),
    AssetReference(Diagnostic),
    Target(AudioError),
}

impl From<AudioError> for DeliveryTemplateError {
    fn from(error: AudioError) -> Self {
        Self::Target(error)
    }
}

impl fmt::Display for DeliveryTemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(diagnostic) | Self::AssetReference(diagnostic) => write!(f, "{}", diagnostic.message),
            Self::Target(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for DeliveryTemplateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Target(error) => Some(error),
            Self::Validation(_) | Self::AssetReference(_) => None,
        }
    }
}

acacia_editor_rs::package_asset!("delivery/delivery.html");

const HOME: &str = "package://acacia-audio/delivery/delivery.html";
const NEW_NAME: &str = "delivery-new-name";
const NEW_REFERENCE: &str = "delivery-new-reference";
const STATUS: &str = "delivery-status";

/// Creates the documents a project delivers with, and shows the one it created.
#[derive(Default)]
pub struct AudioDeliveryWindow {
    gui: Option<EditorGui<Self>>,
    deck: DocumentDeck,
    new_name: String,
    new_reference: String,
}

#[editor_window(
    id = "acacia-audio.delivery",
    title = "Audio Delivery",
    category = "Audio",
    opens = [("acacia.audio.audiolanguagevariants", "acaciadata", 0)]
)]
impl EditorWindow for AudioDeliveryWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(HOME)?;
        self.deck.attach(gui, Some(HOME), |window| &mut window.deck)?;
        DocumentDeck::bind_text(gui, NEW_NAME, |window, text| window.new_name = text)?;
        DocumentDeck::bind_text(gui, NEW_REFERENCE, |window, text| window.new_reference = text)?;
        create_button(gui, "delivery-new-profile", "New Conversion Profile", |window| {
            Ok(conversion::conversion_template(window.new_name.trim()))
        })?;
        create_button(gui, "delivery-new-language", "New Language Document", |window| {
            language::language_template(window.new_reference.trim()).map_err(|error| error.to_string())
        })?;
        create_button(gui, "delivery-new-dialogue", "New Dialogue Event", |window| {
            dialogue::dialogue_template(window.new_name.trim(), window.new_reference.trim())
                .map_err(|error| error.to_string())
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
            .open_asset_for(self.gui.as_ref(), "The delivery window has no GUI", asset, path)?;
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

/// A button that creates a document from the name field and opens it.
fn create_button(
    gui: &EditorGui<AudioDeliveryWindow>,
    id: &str,
    label: &'static str,
    template: fn(&AudioDeliveryWindow) -> Result<String, String>,
) -> Result<(), acacia_editor_rs::EditorGuiError> {
    gui.on_action(id, move |window, gui, action| {
        if action.event.what()
            != (
                acacia_editor_rs::ui::UIEventId::Click,
                acacia_editor_rs::ui::UIEventPhase::End,
            )
        {
            return Ok(());
        }
        let name = window.new_name.trim().to_owned();
        let created = template(window).and_then(|text| {
            window
                .deck
                .create_and_open(gui, &name, &text, label)
                .map_err(|error| error.to_string())
        });
        let Some(presentation) = gui.presentation()? else {
            return Ok(());
        };
        if let Some(status) = presentation.find_element(STATUS)? {
            presentation.set_text(status, &created.err().unwrap_or_default())?;
        }
        Ok(())
    })
}

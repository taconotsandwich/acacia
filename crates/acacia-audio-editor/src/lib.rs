//! The acacia-audio package's editor. Each module holds one part of the audio
//! editor, and its documents live under `editor-assets/<module>/`, loaded as
//! `package://acacia-audio/<module>/<document>`.
//!
//! [`document`] is the host they share: a module mounts a panel with
//! `audio_panel!` and checks a document with `document_check!`, from its own
//! files.

mod delivery;
pub mod document;
pub mod event;
pub mod graph;
mod live;
mod media;
pub mod mixer;
mod music;
pub mod preview;
mod remote;
mod spatial;
mod sync;
mod timeline;

use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{EditorGui, EditorWindow, EditorWindows, WindowHandle, editor_window};

use document::{DocumentDeck, create_asset};

acacia_editor_rs::package_asset!("audio.html");

const HOME: &str = "package://acacia-audio/audio.html";
const HUB_NAME: &str = "audio-new-name";
const HUB_STATUS: &str = "audio-hub-status";

/// The audio window: the hub that creates documents, and the deck that shows
/// the one the asset browser or the hub opened in it.
#[derive(Default)]
struct AudioWindow {
    gui: Option<EditorGui<Self>>,
    deck: DocumentDeck,
    new_name: String,
}

#[editor_window(
    id = "acacia-audio.window",
    title = "Audio",
    category = "Audio",
    opens = [
        ("acacia.audio.audioevent", "acaciadata", 0),
        ("acacia.audio.audiosnapshot", "acaciadata", 0),
        ("acacia.audio.audiostategroup", "acaciadata", 0),
        ("acacia.audio.audiosurfacematerial", "acaciadata", 0),
        ("acacia.audio.audioconversionprofile", "acaciadata", 0)
    ]
)]
impl EditorWindow for AudioWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        self.gui = Some(gui.clone());
        gui.load(HOME)?;
        self.deck
            .attach(gui, Some(HOME), |window| &mut window.deck)?;
        gui.on_action(HUB_NAME, |window, _, action| {
            if let Some(text) = document::action_text(&action)? {
                window.new_name = text;
            }
            Ok(())
        })?;
        hub_button(gui, "audio-new-event", |window, gui| {
            window.create_document(gui, "New Audio Event", event::event_template)
        })?;
        hub_button(gui, "audio-new-snapshot", |window, gui| {
            window.create_document(gui, "New Audio Snapshot", event::snapshot_template)
        })?;
        hub_button(gui, "audio-new-graph", |window, _| {
            graph::create_graph(window.new_name.trim()).map(|_| ())
        })?;
        hub_button(gui, "audio-open-mixer", |_, _| {
            EditorWindows::open::<mixer::AudioMixerWindow>().map(|_| ())
        })
    }

    fn on_asset_opened(
        &mut self,
        _window: &WindowHandle,
        asset: &str,
        path: &str,
    ) -> Result<(), String> {
        let gui = self.gui.clone().ok_or("The audio window has no GUI")?;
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

impl AudioWindow {
    fn create_document(
        &mut self,
        gui: &EditorGui<Self>,
        label: &str,
        template: fn(&str) -> String,
    ) -> Result<(), String> {
        let name = self.new_name.trim().to_string();
        let (id, path) = create_asset(&name, &template(&name), label)?;
        self.deck.open_asset(gui, &id, &path)
    }
}

/// A hub button whose failure shows in the hub's status line.
fn hub_button(
    gui: &EditorGui<AudioWindow>,
    id: &str,
    run: fn(&mut AudioWindow, &EditorGui<AudioWindow>) -> Result<(), String>,
) -> Result<(), String> {
    gui.on_action(id, move |window, gui, action| {
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        let message = run(window, gui).err().unwrap_or_default();
        let presentation = gui.presentation()?;
        if let Some(status) = presentation.find_element(HUB_STATUS)? {
            presentation.set_text(status, &message)?;
        }
        Ok(())
    })
}

//! The window on a remote game.

use std::time::Instant;

use acacia_editor_rs::ui::{UIEventId, UIEventPhase};
use acacia_editor_rs::{EditorGui, EditorGuiError, EditorWindow, WindowHandle, editor_window};

use crate::live::views::{Refresh, Shown};
use acacia_audio_session_editor::document::{action_text, host};
use acacia_audio_session_editor::live::LiveOptions;

use super::changes::parse_rows;
use super::controls::controls;
use super::save::{Sources, event_asset, save};
use super::session::RemoteSession;

acacia_editor_rs::package_asset!("remote/remote.html");
const DOCUMENT: &str = "package://acacia-audio/remote/remote.html";
/// As many controls as one label is asked to hold.
const SHOWN_CONTROLS: usize = 200;

#[derive(Default)]
pub struct AudioRemoteWindow {
    gui: Option<EditorGui<Self>>,
    session: RemoteSession,
    sources: Option<Sources>,
    address: String,
    token: String,
    control: String,
    value: String,
    rows: String,
    result: String,
    refresh: Refresh,
    shown: Shown,
}

type Act = fn(&mut AudioRemoteWindow) -> Result<String, String>;

fn bind_click(gui: &EditorGui<AudioRemoteWindow>, id: &str, act: Act) -> Result<(), EditorGuiError> {
    gui.on_action(id, move |window, _, action| {
        if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
            window.result = act(window).unwrap_or_else(|error| error);
            window.refresh.hurry();
        }
        Ok(())
    })
}

fn bind_text(
    gui: &EditorGui<AudioRemoteWindow>,
    id: &str,
    field: fn(&mut AudioRemoteWindow) -> &mut String,
) -> Result<(), EditorGuiError> {
    gui.on_action(id, move |window, _, action| {
        if let Some(text) = action_text(&action)? {
            *field(window) = text;
        }
        Ok(())
    })
}

impl AudioRemoteWindow {
    fn sources(&mut self) -> Result<&mut Sources, String> {
        self.sources
            .as_mut()
            .ok_or_else(|| "The window is not open.".to_owned())
    }

    fn connect(&mut self) -> Result<String, String> {
        let options = LiveOptions::default();
        self.session
            .connect(&self.address, &self.token, options)
            .map_err(|error| error.to_string())?;
        Ok(format!("Connecting to {}.", self.address.trim()))
    }

    fn disconnect(&mut self) -> Result<String, String> {
        self.session.disconnect();
        Ok("Disconnected. The changes kept here stay.".to_owned())
    }

    /// The control is looked for in the newest report, so what it acts on is what
    /// the game has now.
    fn play(&mut self) -> Result<String, String> {
        let observation = self
            .session
            .observation()
            .ok_or("The game's audio has not been inspected yet.")?;
        let key = self.control.trim();
        let list = controls(&observation.snapshot);
        let control = list.iter().find(|control| control.key == key);
        let control = control.ok_or_else(|| format!("The game has no control '{key}'."))?;
        let edit = control.edit(&self.value).map_err(|error| error.to_string())?;
        self.session
            .play(edit, &|instance| Ok(event_asset(instance)?))
            .map_err(|error| error.to_string())?;
        Ok(format!("Played {key}."))
    }

    fn named_rows(&self) -> Result<Vec<usize>, String> {
        parse_rows(&self.rows, self.session.changes().len()).map_err(|error| error.to_string())
    }

    fn save(&mut self) -> Result<String, String> {
        let rows = self.named_rows()?;
        let Some(sources) = self.sources.as_mut() else {
            return Err("The window is not open.".to_owned());
        };
        save(&self.session, sources, &rows)
    }

    fn discard(&mut self) -> Result<String, String> {
        let rows = self.named_rows()?;
        self.session.discard(&rows);
        Ok(format!("Discarded {} changes.", rows.len()))
    }

    fn undo(&mut self) -> Result<String, String> {
        host::undo().map_err(|error| error.to_string())?;
        Ok("Undone.".to_owned())
    }

    fn redo(&mut self) -> Result<String, String> {
        host::redo().map_err(|error| error.to_string())?;
        Ok("Redone.".to_owned())
    }

    fn controls_text(&self) -> String {
        let Some(observation) = self.session.observation() else {
            return String::new();
        };
        let lines: Vec<String> = controls(&observation.snapshot)
            .iter()
            .take(SHOWN_CONTROLS)
            .map(|control| format!("{}: {}", control.key, control.now))
            .collect();
        lines.join("\n")
    }
}

#[editor_window(id = "acacia-audio.remote", title = "Remote Audio", category = "Audio")]
impl EditorWindow for AudioRemoteWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        self.sources = Some(Sources::open()?);
        gui.load(DOCUMENT)?;
        bind_text(gui, "remote-address", |window| &mut window.address)?;
        bind_text(gui, "remote-token", |window| &mut window.token)?;
        bind_text(gui, "remote-control", |window| &mut window.control)?;
        bind_text(gui, "remote-value", |window| &mut window.value)?;
        bind_text(gui, "remote-rows", |window| &mut window.rows)?;
        bind_click(gui, "remote-connect", Self::connect)?;
        bind_click(gui, "remote-disconnect", Self::disconnect)?;
        bind_click(gui, "remote-play", Self::play)?;
        bind_click(gui, "remote-save", Self::save)?;
        bind_click(gui, "remote-discard", Self::discard)?;
        bind_click(gui, "remote-undo", Self::undo)?;
        bind_click(gui, "remote-redo", Self::redo)?;
        Ok(())
    }

    fn on_update(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if !self.refresh.due(Instant::now()) {
            return Ok(());
        }
        let Some(gui) = self.gui.clone() else {
            return Ok(());
        };
        let homes = self.session.homes();
        let texts = self.sources()?.texts(&homes)?;
        self.session.update(&texts);
        let pending = self.session.pending(&texts);
        window.properties_mut()?.has_unsaved_changes = pending > 0;
        let (status, notes) = (self.session.status_text(), self.session.notes_text());
        let (rows, list) = (self.session.rows_text(&texts), self.controls_text());
        let result = self.result.clone();
        self.shown.write(
            &gui,
            &[
                ("remote_status", &status),
                ("remote_result", &result),
                ("remote_notes", &notes),
                ("remote_changes", &rows),
                ("remote_controls", &list),
            ],
        )?;
        Ok(())
    }

    fn save_changes_message(&self) -> String {
        "Save the changes kept from the game before closing?".into()
    }

    fn save_changes(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let rows: Vec<usize> = (0..self.session.changes().len()).collect();
        let Some(sources) = self.sources.as_mut() else {
            return Ok(());
        };
        save(&self.session, sources, &rows)?;
        window.properties_mut()?.has_unsaved_changes = false;
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.session.disconnect();
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/remote/window.rs"]
mod tests;

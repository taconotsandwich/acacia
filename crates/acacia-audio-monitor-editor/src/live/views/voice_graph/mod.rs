//! The voice graph window: what each voice puts into the mix, the HDR windows on
//! its way out, and the room route it takes to each listener.

mod model;
pub(crate) mod show;

use std::time::Instant;

use acacia_editor_rs::{EditorGui, EditorWindow, WindowHandle, editor_window};
use acacia_zone_editor::debugger::window::ZoneQueryDebuggerWindow;

use crate::live::views::{Refresh, Shown};
use acacia_audio_session_editor::document::action_text;
use acacia_audio_session_editor::live::LiveLink;

pub use model::{VoiceGraphQueryError, VoiceGraphText, VoiceGraphView};
pub use show::MAX_ROWS;

acacia_editor_rs::package_asset!("live/voice_graph.html");

const DOCUMENT: &str = "package://acacia-audio/live/voice_graph.html";

#[derive(Default)]
pub struct AudioVoiceGraphWindow {
    gui: Option<EditorGui<Self>>,
    live: Option<LiveLink>,
    view: VoiceGraphView,
    debugger_status: String,
    refresh: Refresh,
    shown: Shown,
}

#[editor_window(id = "acacia-audio.voice-graph", title = "Audio Voice Graph", category = "Audio")]
impl EditorWindow for AudioVoiceGraphWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        self.gui = Some(gui.clone());
        self.live = Some(LiveLink::shared().map_err(|error| error.to_string())?);
        gui.load(DOCUMENT)?;
        gui.on_action("voice-graph-voice", |window, _, action| {
            if let Some(text) = action_text(&action).map_err(|error| error.to_string())? {
                window.view.voice_field = text;
                window.refresh.hurry();
            }
            Ok(())
        })?;
        gui.on_action("voice-graph-listener", |window, _, action| {
            if let Some(text) = action_text(&action).map_err(|error| error.to_string())? {
                window.view.listener_field = text;
                window.refresh.hurry();
            }
            Ok(())
        })?;
        gui.on_action("voice-graph-inspect-zone", |window, _, _| {
            window.debugger_status = match window.view.selected_listener_query() {
                Ok(request) => match ZoneQueryDebuggerWindow::open_for_query(request) {
                    Ok(_) => "Opened Zone Query Debugger for active listener.".to_owned(),
                    Err(error) => error.to_string(),
                },
                Err(message) => message.to_string(),
            };
            window.refresh.hurry();
            Ok(())
        })
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), String> {
        let now = Instant::now();
        if let Some(live) = &mut self.live {
            live.update();
            self.view.update(live);
        }
        if !self.refresh.due(now) {
            return Ok(());
        }
        let Some(gui) = self.gui.clone() else {
            return Ok(());
        };
        let text = self.view.text();
        self.shown
            .write(
                &gui,
                &[
                    ("voice_graph_status", &text.status),
                    ("voice_graph_windows", &text.windows),
                    ("voice_graph_voices", &text.voices),
                    ("voice_graph_listeners", &text.listeners),
                    ("voice_graph_debugger_status", &self.debugger_status),
                    ("voice_graph_reverb_sends", &text.reverb_sends),
                ],
            )
            .map_err(|error| error.to_string())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), String> {
        self.live = None;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/live/views/voice_graph.rs"]
mod tests;

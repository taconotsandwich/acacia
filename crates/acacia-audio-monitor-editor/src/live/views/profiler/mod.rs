//! The profiler window: voices, events, buses, effect cost, memory, banks and
//! starvation, as the game's own inspection reports them.

mod model;
mod show;

use std::time::Instant;

use acacia_editor_rs::{EditorGui, EditorWindow, WindowHandle, editor_window};

use crate::live::views::{Refresh, Shown};
use acacia_audio_session_editor::document::action_text;
use acacia_audio_session_editor::live::LiveLink;

pub use model::{LOOK_AGED_AFTER, ProfilerText, ProfilerView};
pub use show::{MAX_ROWS, block_budget_micros, bytes, share};

acacia_editor_rs::package_asset!("live/profiler.html");

const DOCUMENT: &str = "package://acacia-audio/live/profiler.html";

#[derive(Default)]
pub struct AudioProfilerWindow {
    gui: Option<EditorGui<Self>>,
    live: Option<LiveLink>,
    view: ProfilerView,
    refresh: Refresh,
    shown: Shown,
}

#[editor_window(id = "acacia-audio.profiler", title = "Audio Profiler", category = "Audio")]
impl EditorWindow for AudioProfilerWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        self.gui = Some(gui.clone());
        self.live = Some(LiveLink::shared().map_err(|error| error.to_string())?);
        gui.load(DOCUMENT)?;
        gui.on_action("profiler-follow", |window, _, action| {
            if let Some(text) = action_text(&action).map_err(|error| error.to_string())? {
                window.view.follow(&text);
                window.refresh.hurry();
            }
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
        let text = self.view.text(now);
        self.shown
            .write(
                &gui,
                &[
                    ("profiler_status", &text.status),
                    ("profiler_summary", &text.summary),
                    ("profiler_followed", &text.followed),
                    ("profiler_render", &text.render),
                    ("profiler_trouble", &text.trouble),
                    ("profiler_memory", &text.memory),
                    ("profiler_buses", &text.buses),
                    ("profiler_effects", &text.effects),
                    ("profiler_voices", &text.voices),
                    ("profiler_events", &text.events),
                    ("profiler_banks", &text.banks),
                    ("profiler_spatial", &text.spatial),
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
#[path = "../../../tests/live/views/profiler.rs"]
mod tests;

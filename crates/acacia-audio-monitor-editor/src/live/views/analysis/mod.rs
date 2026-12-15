//! The analysis window: spectrum, loudness, peak and RMS of a game's bus or a
//! clip file, in the units the user picks.

mod clip;
mod model;
mod show;

use std::path::PathBuf;
use std::time::Instant;

use acacia_editor_rs::ui::{UIEventId, UIEventPhase};
use acacia_editor_rs::{EditorContext, EditorGui, EditorWindow, WindowHandle, editor_window};

use crate::live::views::{Refresh, Shown};
use acacia_audio_session_editor::document::action_text;
use acacia_audio_session_editor::live::LiveLink;

pub use clip::ClipReading;
pub use model::{AnalysisText, AnalysisView, HELD_AFTER, SpectrumAnalysisError, SpectrumFields};
pub use show::{GRAPH_COLUMNS, GRAPH_SIZE, MAX_ROWS, Units};

acacia_editor_rs::package_asset!("live/analysis.html");

const DOCUMENT: &str = "package://acacia-audio/live/analysis.html";

#[derive(Default)]
pub struct AudioAnalysisWindow {
    gui: Option<EditorGui<Self>>,
    project: Option<PathBuf>,
    live: Option<LiveLink>,
    view: AnalysisView,
    refresh: Refresh,
    shown: Shown,
}

impl AudioAnalysisWindow {
    fn bind_field(
        gui: &EditorGui<Self>,
        id: &str,
        field: fn(&mut AnalysisView) -> &mut String,
    ) -> Result<(), acacia_editor_rs::EditorGuiError> {
        gui.on_action(id, move |window, _, action| {
            if let Some(text) = action_text(&action)? {
                *field(&mut window.view) = text;
            }
            Ok(())
        })
    }

    fn bind_click(
        gui: &EditorGui<Self>,
        id: &str,
        act: fn(&mut Self) -> Result<(), String>,
    ) -> Result<(), acacia_editor_rs::EditorGuiError> {
        gui.on_action(id, move |window, _, action| {
            if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
                act(window)?;
                window.refresh.hurry();
            }
            Ok(())
        })
    }

    fn read_bus(&mut self) -> Result<(), String> {
        if let Some(live) = &mut self.live {
            self.view.analyze_bus(live);
        }
        Ok(())
    }

    fn read_clip(&mut self) -> Result<(), String> {
        self.view.analyze_clip(self.project.as_deref());
        Ok(())
    }

    fn reset(&mut self) -> Result<(), String> {
        if let Some(live) = &mut self.live {
            self.view.reset(live);
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), String> {
        if let Some(live) = &mut self.live {
            self.view.stop(live);
        }
        Ok(())
    }

    fn toggle_units(&mut self) -> Result<(), String> {
        self.view.units = self.view.units.toggled();
        Ok(())
    }
}

#[editor_window(id = "acacia-audio.analysis", title = "Audio Analysis", category = "Audio")]
impl EditorWindow for AudioAnalysisWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        let context = EditorContext::current()?;
        self.project = context.project_root().map(ToOwned::to_owned);
        self.live = Some(LiveLink::shared()?);
        gui.load(DOCUMENT)?;
        Self::bind_field(gui, "analysis-bus", |view| &mut view.bus_field)?;
        Self::bind_field(gui, "analysis-clip", |view| &mut view.clip_field)?;
        Self::bind_field(gui, "analysis-window-size", |view| &mut view.fields.window_size)?;
        Self::bind_field(gui, "analysis-window", |view| &mut view.fields.window)?;
        Self::bind_field(gui, "analysis-hop", |view| &mut view.fields.hop_size)?;
        Self::bind_field(gui, "analysis-min-hz", |view| &mut view.fields.min_hz)?;
        Self::bind_field(gui, "analysis-max-hz", |view| &mut view.fields.max_hz)?;
        Self::bind_click(gui, "analysis-read-bus", Self::read_bus)?;
        Self::bind_click(gui, "analysis-read-clip", Self::read_clip)?;
        Self::bind_click(gui, "analysis-reset", Self::reset)?;
        Self::bind_click(gui, "analysis-stop", Self::stop)?;
        Self::bind_click(gui, "analysis-units", Self::toggle_units)?;
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let now = Instant::now();
        if let Some(live) = &mut self.live {
            live.update();
            self.view.update(live, now);
        }
        if !self.refresh.due(now) {
            return Ok(());
        }
        let Some(gui) = self.gui.clone() else {
            return Ok(());
        };
        let text = self.view.text(now);
        self.shown.write(
            &gui,
            &[
                ("analysis_status", &text.status),
                ("analysis_buses", &text.buses),
                ("analysis_levels", &text.levels),
                ("analysis_loudness", &text.loudness),
                ("analysis_spectrum", &text.spectrum),
                ("analysis_graph", &text.graph),
            ],
        )?;
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let Some(live) = &mut self.live {
            // Best effort: the link goes with the last window that holds it.
            self.view.stop(live);
        }
        self.live = None;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/live/views/analysis.rs"]
mod tests;

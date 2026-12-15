//! The capture window: a capture of what a game does, which replays exactly if
//! it is whole, and looks at what a game reports, which never can.

mod file;
mod model;
mod replay;
mod show;

use std::path::PathBuf;
use std::time::Instant;

use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{EditorContext, EditorGui, EditorWindow, WindowHandle, editor_window};

use crate::live::views::{Refresh, Shown};
use acacia_audio_session_editor::document::action_text;
use acacia_audio_session_editor::live::LiveLink;

pub use file::{LooksFile, ProfileLook, RecordingError, captures_dir, newest_capture};
pub use model::{LOG_PATIENCE, MAX_LOOKS, RecordingText, RecordingView};
pub use replay::{Pass, Reading};
pub use show::MAX_ROWS;

acacia_editor_rs::package_asset!("live/recording.html");

const DOCUMENT: &str = "package://acacia-audio/live/recording.html";

#[derive(Default)]
pub struct AudioCaptureWindow {
    gui: Option<EditorGui<Self>>,
    project: Option<PathBuf>,
    live: Option<LiveLink>,
    view: RecordingView,
    refresh: Refresh,
    shown: Shown,
}

impl AudioCaptureWindow {
    fn bind_click(gui: &EditorGui<Self>, id: &str, act: fn(&mut Self)) -> Result<(), acacia_editor_rs::EditorGuiError> {
        gui.on_action(id, move |window, _, action| {
            if action.event.what() == (UiEventId::Click, UiEventPhase::End) {
                act(window);
                window.refresh.hurry();
            }
            Ok(())
        })
    }
}

#[editor_window(id = "acacia-audio.capture", title = "Audio Capture", category = "Audio")]
impl EditorWindow for AudioCaptureWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        let context = EditorContext::current()?;
        self.project = context.project_root().map(ToOwned::to_owned);
        self.live = Some(LiveLink::shared()?);
        gui.load(DOCUMENT)?;
        gui.on_action("recording-file", |window, _, action| {
            if let Some(text) = action_text(&action)? {
                window.view.file_field = text;
            }
            Ok(())
        })?;
        Self::bind_click(gui, "recording-capture", |window| {
            if let Some(live) = &mut window.live {
                window.view.start_capture(live, window.project.as_deref());
            }
        })?;
        Self::bind_click(gui, "recording-capture-stop", |window| {
            if let Some(live) = &mut window.live {
                window.view.stop_capture(live);
            }
        })?;
        Self::bind_click(gui, "recording-looks", |window| {
            window.view.start_looks(Instant::now());
        })?;
        Self::bind_click(gui, "recording-looks-stop", |window| {
            window.view.stop_looks(window.project.as_deref());
        })?;
        Self::bind_click(gui, "recording-open", |window| {
            window.view.open_named(window.project.as_deref());
        })?;
        Self::bind_click(gui, "recording-newest", |window| {
            window.view.open_newest(window.project.as_deref());
        })?;
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let now = Instant::now();
        if let Some(live) = &mut self.live {
            live.update();
            self.view.update(live, self.project.as_deref(), now);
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
                ("recording_status", &text.status),
                ("recording_verdict", &text.verdict),
                ("recording_detail", &text.detail),
            ],
        )?;
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.live = None;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/live/views/recording.rs"]
mod tests;

//! The voice graph view: the newest look at the mix, for every voice or the one
//! the box names.

use std::sync::Arc;

use acacia_audio::VoiceId;

use super::show::{voices_text, windows_text};
use crate::live::views::{LiveSource, status_line};
use acacia_audio_session_editor::live::{LiveObservation, LiveStatus};

/// What the document shows, one value per binding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceGraphText {
    pub status: String,
    pub windows: String,
    pub voices: String,
}

/// The state of the voice graph window.
#[derive(Debug, Default)]
pub struct VoiceGraphView {
    pub voice_field: String,
    status: Option<LiveStatus>,
    seen: Option<Arc<LiveObservation>>,
}

impl VoiceGraphView {
    /// Take in what the link has heard. With no game there is nothing to read:
    /// the last one's values would pass for its successor's.
    pub fn update(&mut self, source: &impl LiveSource) {
        self.status = source.status();
        self.seen = self
            .status
            .is_some()
            .then(|| source.observation())
            .flatten();
    }

    /// What to show now.
    pub fn text(&self) -> VoiceGraphText {
        let status = status_line(self.status.as_ref(), self.seen.is_some());
        let Some(seen) = &self.seen else {
            return VoiceGraphText {
                status,
                ..Default::default()
            };
        };
        let typed = self.voice_field.trim();
        let voices = if typed.is_empty() {
            voices_text(&seen.snapshot, None)
        } else if let Ok(voice) = typed.parse() {
            voices_text(&seen.snapshot, Some(VoiceId(voice)))
        } else {
            format!("'{typed}' is not a voice's number.")
        };
        VoiceGraphText {
            status,
            windows: windows_text(&seen.snapshot),
            voices,
        }
    }
}

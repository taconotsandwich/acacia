//! The voice graph view: the newest look at the mix, for every voice or the one
//! the box names.

use std::sync::Arc;

use acacia_audio::{GeometryDimension, VoiceId};
use acacia_zone_editor::debugger::report::{ZoneDebugDimension, ZoneDebugQueryRequest};

use super::show::{listeners_text, reverb_sends_text, voices_text, windows_text};
use crate::live::views::{LiveSource, status_line};
use acacia_audio_session_editor::live::{LiveObservation, LiveStatus};

/// What the document shows, one value per binding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceGraphText {
    pub status: String,
    pub windows: String,
    pub voices: String,
    pub listeners: String,
    pub reverb_sends: String,
}

/// The state of the voice graph window.
#[derive(Debug, Default)]
pub struct VoiceGraphView {
    pub voice_field: String,
    pub listener_field: String,
    status: Option<LiveStatus>,
    seen: Option<Arc<LiveObservation>>,
}

impl VoiceGraphView {
    /// Take in what the link has heard. With no game there is nothing to read:
    /// the last one's values would pass for its successor's.
    pub fn update(&mut self, source: &impl LiveSource) {
        self.status = source.status();
        self.seen = self.status.is_some().then(|| source.observation()).flatten();
    }

    /// Builds a `Zone Query Debugger` query targeting the selected or first active listener.
    pub fn selected_listener_query(&self) -> Result<ZoneDebugQueryRequest, String> {
        let seen = self
            .seen
            .as_ref()
            .ok_or_else(|| "Connect to a playing game to inspect a listener zone query.".to_owned())?;
        let typed = self.listener_field.trim();
        let requested_index = if typed.is_empty() {
            None
        } else {
            Some(
                typed
                    .parse::<usize>()
                    .map_err(|_| format!("'{typed}' is not a listener slot index."))?,
            )
        };
        if let Some(spatial) = &seen.snapshot.spatial {
            let entry = if let Some(idx) = requested_index {
                spatial
                    .listeners
                    .iter()
                    .find(|entry| entry.index == idx && entry.enabled)
                    .ok_or_else(|| format!("Listener slot {idx} is not active."))?
            } else {
                spatial
                    .listeners
                    .iter()
                    .find(|entry| entry.enabled)
                    .ok_or_else(|| "No active audio listener is present.".to_owned())?
            };
            return Ok(ZoneDebugQueryRequest {
                dimension: Some(match entry.dimension {
                    GeometryDimension::TwoD => ZoneDebugDimension::TwoD,
                    GeometryDimension::ThreeD => ZoneDebugDimension::ThreeD,
                }),
                point: Some(entry.position),
                layers: Some(entry.zone_layers),
                ..ZoneDebugQueryRequest::default()
            });
        }
        let entry = if let Some(idx) = requested_index {
            seen.snapshot
                .listeners
                .iter()
                .find(|entry| entry.index == idx && entry.listener.enabled)
                .ok_or_else(|| format!("Listener slot {idx} is not active."))?
        } else {
            seen.snapshot
                .listeners
                .iter()
                .find(|entry| entry.listener.enabled)
                .ok_or_else(|| "No active audio listener is present.".to_owned())?
        };
        Ok(ZoneDebugQueryRequest {
            dimension: Some(ZoneDebugDimension::ThreeD),
            point: Some(entry.listener.state.position.to_array()),
            layers: Some(u32::MAX),
            ..ZoneDebugQueryRequest::default()
        })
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
            listeners: listeners_text(&seen.snapshot),
            reverb_sends: reverb_sends_text(&seen.snapshot),
        }
    }
}

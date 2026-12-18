//! The voice graph view: the newest look at the mix, for every voice or the one
//! the box names.

use std::fmt;
use std::num::ParseIntError;
use std::sync::Arc;

use acacia_audio::{AudioVoiceId, GeometryDimension};
use acacia_zone_editor::debugger::report::{ZoneDebugDimension, ZoneDebugQueryRequest};

use super::show::{listeners_text, reverb_sends_text, voices_text, windows_text};
use crate::live::views::{LiveSource, status_line};
use acacia_audio_session_editor::live::{LiveObservation, LiveStatus};

/// Failure when resolving a listener zone debug query from the voice graph view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceGraphQueryError {
    NotConnected,
    InvalidListenerIndex { value: String, source: ParseIntError },
    InactiveListener { index: usize },
    NoActiveListener,
}

impl fmt::Display for VoiceGraphQueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConnected => write!(f, "Connect to a playing game to inspect a listener zone query."),
            Self::InvalidListenerIndex { value, .. } => write!(f, "'{value}' is not a listener slot index."),
            Self::InactiveListener { index } => write!(f, "Listener slot {index} is not active."),
            Self::NoActiveListener => write!(f, "No active audio listener is present."),
        }
    }
}

impl std::error::Error for VoiceGraphQueryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidListenerIndex { source, .. } => Some(source),
            Self::NotConnected | Self::InactiveListener { .. } | Self::NoActiveListener => None,
        }
    }
}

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
    pub fn selected_listener_query(&self) -> Result<ZoneDebugQueryRequest, VoiceGraphQueryError> {
        let seen = self.seen.as_ref().ok_or(VoiceGraphQueryError::NotConnected)?;
        let typed = self.listener_field.trim();
        let requested_index = if typed.is_empty() {
            None
        } else {
            Some(
                typed
                    .parse::<usize>()
                    .map_err(|source| VoiceGraphQueryError::InvalidListenerIndex {
                        value: typed.to_owned(),
                        source,
                    })?,
            )
        };
        if let Some(spatial) = &seen.snapshot.spatial {
            let entry = if let Some(idx) = requested_index {
                spatial
                    .listeners
                    .iter()
                    .find(|entry| entry.index == idx && entry.enabled)
                    .ok_or(VoiceGraphQueryError::InactiveListener { index: idx })?
            } else {
                spatial
                    .listeners
                    .iter()
                    .find(|entry| entry.enabled)
                    .ok_or(VoiceGraphQueryError::NoActiveListener)?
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
                .ok_or(VoiceGraphQueryError::InactiveListener { index: idx })?
        } else {
            seen.snapshot
                .listeners
                .iter()
                .find(|entry| entry.listener.enabled)
                .ok_or(VoiceGraphQueryError::NoActiveListener)?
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
            voices_text(&seen.snapshot, Some(AudioVoiceId(voice)))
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

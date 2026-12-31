use acacia_audio_core::engine::Validate;
use std::collections::HashMap;

use super::AudioState;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_spatial::spatial::paths::VoicePaths;
use acacia_audio_spatial::{
    AudioGeometryDimension, schema::AudioDiffractionSettings, spatial::cone::AudioCone,
    spatial::occlusion::AudioOcclusion,
};
use acacia_audio_voice::voice::source::AudioPlaybackState;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod rooms;

#[cfg(test)]
#[path = "../tests/listener_occlusion.rs"]
pub(crate) mod tests;

impl AudioState {
    /// Read the last accepted additional occlusion for one listener path.
    pub fn voice_listener_occlusion(
        &self,
        voice_id: AudioVoiceId,
        listener: usize,
    ) -> Result<Option<AudioOcclusion>, AudioError> {
        super::listeners::validate_index(listener)?;
        if self.voice_state(voice_id) == AudioPlaybackState::Invalid {
            return Err(AudioError::NoVoiceSlot);
        }
        Ok(self
            .tracked(voice_id)?
            .listener_occlusion
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[listener])
    }

    /// Add occlusion to one listener path, independently of the voice's manual
    /// occlusion. `None` clears this path filter. Point voices filter before
    /// spatialization; soundfields filter before decoding and speaker inserts.
    pub fn set_listener_occlusion(
        &self,
        voice_id: AudioVoiceId,
        listener: usize,
        occlusion: Option<AudioOcclusion>,
    ) -> Result<(), AudioError> {
        super::listeners::validate_index(listener)?;
        if let Some(value) = occlusion {
            value.validate()?;
        }
        if self.voice_state(voice_id) == AudioPlaybackState::Invalid {
            return Err(AudioError::NoVoiceSlot);
        }
        let mut values = self
            .tracked(voice_id)?
            .listener_occlusion
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.send_control(AudioCommand::SetVoiceListenerOcclusion {
            voice_id,
            listener,
            occlusion,
        })?;
        values[listener] = occlusion;
        Ok(())
    }

    pub fn set_cone(&self, voice_id: AudioVoiceId, cone: Option<AudioCone>) -> Result<(), AudioError> {
        cone.as_ref().map_or(Ok(()), AudioCone::validate)?;
        self.send_spatial_control(voice_id, AudioCommand::SetVoiceCone { voice_id, cone })
    }

    pub fn set_occlusion(&self, voice_id: AudioVoiceId, occlusion: AudioOcclusion) -> Result<(), AudioError> {
        occlusion.validate()?;
        self.send_spatial_control(voice_id, AudioCommand::SetVoiceOcclusion { voice_id, occlusion })
    }

    fn send_spatial_control(&self, voice_id: AudioVoiceId, command: AudioCommand) -> Result<(), AudioError> {
        if self.voice_state(voice_id) == AudioPlaybackState::Invalid {
            return Err(AudioError::NoVoiceSlot);
        }
        self.try_send(command).map_err(|_| AudioError::CommandQueueFull)
    }

    /// The route the room graph last published for this voice. A voice no room
    /// separates from its listeners has none.
    pub fn voice_paths(&self, voice: AudioVoiceId) -> VoicePaths {
        self.lanes.spatial.paths.get(&voice).copied().unwrap_or_default()
    }

    /// How routes around portals turn into obstruction.
    pub fn diffraction_settings(&self) -> &AudioDiffractionSettings {
        &self.lanes.spatial.diffraction
    }

    /// Takes effect on the next room update.
    pub fn set_diffraction_settings(&mut self, settings: AudioDiffractionSettings) -> Result<(), AudioError> {
        settings.validate()?;
        self.lanes.spatial.diffraction = settings;
        Ok(())
    }

    /// Rooms, portals, and room resources the last update could not apply.
    pub fn room_issues(&self) -> &[String] {
        &self.lanes.spatial.issues
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenerRoomSnapshot {
    pub listener: usize,
    pub dimension: AudioGeometryDimension,
    pub room: Option<String>,
    pub priority: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoomPortalSnapshot {
    pub dimension: AudioGeometryDimension,
    pub name: String,
    pub front_room: Option<String>,
    pub back_room: Option<String>,
    pub openness: f32,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VoicePortalRouteSnapshot {
    pub voice: AudioVoiceId,
    pub listener: usize,
    pub dimension: AudioGeometryDimension,
    pub source_room: Option<String>,
    pub listener_room: Option<String>,
    pub portals: Vec<String>,
    pub openness: f32,
    pub angle_degrees: f32,
    pub transmission_gain: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpatialRoomSnapshot {
    pub listener_rooms: Vec<ListenerRoomSnapshot>,
    pub portals: Vec<RoomPortalSnapshot>,
    pub routes: Vec<VoicePortalRouteSnapshot>,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl SpatialRoomSnapshot {
    pub(crate) fn is_empty(&self) -> bool {
        self.listener_rooms.is_empty() && self.portals.is_empty() && self.routes.is_empty()
    }
}

#[derive(Default)]
pub(crate) struct SpatialState {
    /// Only voices with a route; absent means no route was published.
    paths: HashMap<AudioVoiceId, VoicePaths>,
    issues: Vec<String>,
    snapshot: SpatialRoomSnapshot,
    diffraction: AudioDiffractionSettings,
}

impl SpatialState {
    pub(crate) fn snapshot(&self) -> &SpatialRoomSnapshot {
        &self.snapshot
    }

    pub(crate) fn clear_runtime(&mut self) {
        self.paths.clear();
        self.issues.clear();
        self.snapshot = SpatialRoomSnapshot::default();
    }
}

#[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
impl SpatialState {
    /// True when the room graph published a path from this voice to `listener`.
    pub(super) fn has_route(&self, voice: AudioVoiceId, listener: usize) -> bool {
        self.paths.get(&voice).is_some_and(|paths| paths.0[listener].is_some())
    }
}

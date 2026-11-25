use super::AudioState;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_spatial::GeometryOcclusionOptionsInternal;
#[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
use acacia_audio_spatial::ListenerSelectionInternal;
use acacia_audio_spatial::geometry::{GeometryVoice, invalid};
use acacia_audio_spatial::{
    geometry::GeometryOcclusionOptions, geometry::GeometryOcclusionState,
    spatial::listeners::MAX_LISTENERS, spatial::occlusion::OcclusionParams,
};
#[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
use acacia_audio_spatial::{
    geometry::GeometryOcclusionStatus, spatial::listeners::ListenerSelection,
};
use acacia_audio_voice::voice::source::VoiceState;
use glam::Vec3;
#[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
use std::sync::atomic::Ordering;

#[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
pub struct GeometryRay {
    pub source: Vec3,
    pub listener: Vec3,
    pub listener_index: usize,
    pub source_entity: Option<acacia_core::Entity>,
    pub options: GeometryOcclusionOptions,
}

pub(super) fn position_update(command: &AudioCommand) -> Option<(VoiceId, Option<Vec3>)> {
    let (voice, position, rotation) = match command {
        AudioCommand::SetVoicePosition {
            voice_id,
            position,
            source_rotation,
        } => (*voice_id, Some(*position), *source_rotation),
        AudioCommand::UpdateVoice {
            voice_id,
            spatial,
            source_rotation,
            ..
        } => (
            *voice_id,
            spatial.as_ref().map(|value| value.position),
            *source_rotation,
        ),
        AudioCommand::SetVoiceSpatial { voice_id, spatial } => {
            (*voice_id, Some(spatial.position), None)
        }
        _ => return None,
    };
    if position.is_some_and(|value| !value.is_finite())
        || rotation.is_some_and(|value| {
            acacia_audio_core::channels::ambisonics::normalize_rotation(value).is_err()
        })
    {
        return None;
    }
    Some((voice, position))
}

impl AudioState {
    pub fn voice_geometry_occlusion(
        &self,
        voice: VoiceId,
    ) -> Result<Option<GeometryOcclusionState>, AudioError> {
        if self.voice_state(voice) == VoiceState::Inactive {
            return Err(AudioError::NoVoiceSlot);
        }
        Ok(self
            .tracked(voice)?
            .geometry
            .as_ref()
            .map(|value| value.state))
    }

    /// Enable automatic physics queries for this voice. Geometry owns its
    /// per-listener path filters until disabled; manual voice occlusion remains
    /// independent. The first query runs in the next audio spatial update.
    /// A missing physics world clears path filters and reports WorldUnavailable.
    pub fn set_geometry_occlusion(
        &mut self,
        voice: VoiceId,
        options: Option<GeometryOcclusionOptions>,
    ) -> Result<(), AudioError> {
        self.voice_geometry_occlusion(voice)?;
        if let Some(options) = options {
            options.validate()?;
            options.require_support()?;
            if self
                .tracked(voice)?
                .position
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_none()
            {
                return Err(invalid(
                    "geometry occlusion requires a spatial voice position",
                ));
            }
        } else if self.tracked(voice)?.geometry.is_none() {
            return Ok(());
        }
        self.set_listener_occlusions(voice, [None; MAX_LISTENERS])?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("tracked voice")
            .geometry = options.map(GeometryVoice::new);
        Ok(())
    }

    fn set_listener_occlusions(
        &self,
        voice_id: VoiceId,
        occlusion: [Option<OcclusionParams>; MAX_LISTENERS],
    ) -> Result<(), AudioError> {
        let mut current = self
            .tracked(voice_id)?
            .listener_occlusion
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *current != occlusion {
            self.send_control(AudioCommand::SetVoiceListenerOcclusions {
                voice_id,
                occlusion,
            })?;
            *current = occlusion;
        }
        Ok(())
    }

    /// The binary form of [`Self::update_geometry_transmission`]: a hit applies
    /// `blocked`.
    #[cfg(all(test, any(feature = "physics-2d", feature = "physics-3d")))]
    pub(crate) fn update_geometry_occlusion(
        &mut self,
        delta_seconds: f32,
        mut query: impl FnMut(GeometryRay) -> Option<bool>,
    ) {
        self.update_geometry_transmission(delta_seconds, |ray| {
            let blocked = ray.options.blocked;
            Some(query(ray)?.then_some(blocked))
        });
    }
}

#[cfg(all(test, any(feature = "physics-2d", feature = "physics-3d")))]
#[path = "../tests/geometry_occlusion.rs"]
#[cfg(feature = "test-support")]
pub mod tests;

#[cfg(all(test, any(feature = "physics-2d", feature = "physics-3d")))]
#[path = "../tests/geometry_occlusion.rs"]
#[cfg(not(feature = "test-support"))]
mod tests;

#[cfg(all(test, any(feature = "physics-2d", feature = "physics-3d")))]
#[path = "../tests/geometry_transmission.rs"]
#[cfg(feature = "test-support")]
pub mod transmission_tests;

#[cfg(all(test, any(feature = "physics-2d", feature = "physics-3d")))]
#[path = "../tests/geometry_transmission.rs"]
#[cfg(not(feature = "test-support"))]
mod transmission_tests;

pub trait AudioStateInternal: Sized {
    /// Run the rays due this update. `query` gives the loss along a ray, `None`
    /// inside for a clear ray and `None` outside when the world is unavailable.
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    fn update_geometry_transmission(
        &mut self,
        delta_seconds: f32,
        query: impl FnMut(GeometryRay) -> Option<Option<OcclusionParams>>,
    );
}

impl AudioStateInternal for AudioState {
    /// Run the rays due this update. `query` gives the loss along a ray, `None`
    /// inside for a clear ray and `None` outside when the world is unavailable.
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    fn update_geometry_transmission(
        &mut self,
        delta_seconds: f32,
        mut query: impl FnMut(GeometryRay) -> Option<Option<OcclusionParams>>,
    ) {
        let dt = if delta_seconds.is_finite() {
            f64::from(delta_seconds.max(0.0))
        } else {
            0.0
        };
        let listeners = self.listeners();
        let mut updates = Vec::new();
        for (&voice, tracked) in self.tracked_voices.iter_mut() {
            let Some(geometry) = &mut tracked.geometry else {
                continue;
            };
            if tracked.monitor.read().state.is_terminal() {
                continue;
            }
            geometry.elapsed = (geometry.elapsed + dt).min(60.0);
            let position = *tracked
                .position
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let selected = listeners.select(
                ListenerSelection::from_bits(tracked.listeners.load(Ordering::Acquire)),
                position.unwrap_or(Vec3::ZERO),
            );
            let mask = selected
                .iter()
                .fold(0, |mask, (index, _, _)| mask | (1 << index));
            if geometry.state.status == GeometryOcclusionStatus::Ready
                && geometry.state.checked_listeners == mask
                && position.is_some()
                && geometry.elapsed < f64::from(geometry.state.options.query_interval_seconds)
            {
                continue;
            }
            let source_entity = self
                .tracked_audio_sources
                .iter()
                .find_map(|(source, voices)| voices.contains(&voice).then_some(source.entity));
            let mut state = GeometryOcclusionState {
                status: GeometryOcclusionStatus::Ready,
                checked_listeners: 0,
                blocked_listeners: 0,
                ..geometry.state
            };
            let mut values = [None; MAX_LISTENERS];
            if let Some(source) = position {
                for (index, listener, _) in selected.iter() {
                    // Rooms own what lies between a voice and a listener they
                    // separate, so a ray would count their wall a second time.
                    if self.lanes.spatial.has_route(voice, index) {
                        state.checked_listeners |= 1 << index;
                        continue;
                    }
                    let Some(loss) = query(GeometryRay {
                        source,
                        listener: listener.state.position,
                        listener_index: index,
                        source_entity,
                        options: state.options,
                    }) else {
                        state.status = GeometryOcclusionStatus::WorldUnavailable;
                        state.checked_listeners = 0;
                        state.blocked_listeners = 0;
                        values.fill(None);
                        break;
                    };
                    state.checked_listeners |= 1 << index;
                    if let Some(loss) = loss {
                        state.blocked_listeners |= 1 << index;
                        values[index] = Some(loss);
                    }
                }
            } else {
                state.status = GeometryOcclusionStatus::NoPosition;
            }
            updates.push((voice, state, values));
        }
        for (voice, state, values) in updates {
            if self.set_listener_occlusions(voice, values).is_ok() {
                let geometry = self
                    .tracked_voices
                    .get_mut(&voice)
                    .and_then(|value| value.geometry.as_mut())
                    .expect("queried geometry voice");
                geometry.state = state;
                geometry.elapsed = 0.0;
            }
        }
    }
}

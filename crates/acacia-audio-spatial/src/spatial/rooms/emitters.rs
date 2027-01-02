//! Where a multi-position emitter puts its voice. A voice has one position of
//! its own, so every other place it sounds from is a path from there: the direct
//! path carries the position nearest each listener, and in multi-source mode one
//! undelayed tap carries each of the others.

use acacia_core::engine::ToGlam;
use glam::{Quat, Vec3};

use super::{RoomGraph, RoomSpace};
use crate::spatial::paths::{VoicePath, VoicePaths, VoiceTap};
use crate::{AudioDiffractionSettings, AudioListenerSelection, ListenerSet, MultiPositionEmitter, MultiPositionMode};
use acacia_audio_core::AudioError;

const EMITTER_TAP: u32 = 1 << 16;

/// An emitter's positions in world space, at least one of them.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceEmitter {
    positions: Box<[Vec3]>,
    mode: MultiPositionMode,
}

impl VoiceEmitter {
    /// `emitter` moved by its entity's transform. Scale does not apply.
    pub fn placed(emitter: &MultiPositionEmitter, translation: Vec3, rotation: Quat) -> Result<Self, AudioError> {
        emitter.validate()?;
        let positions: Box<[Vec3]> = emitter
            .positions()
            .iter()
            .map(|position| translation + rotation * *position)
            .collect();
        if positions.iter().any(|position| !position.is_finite()) {
            return Err(AudioError::InvalidParameter {
                name: "multi-position emitter",
                reason: "its transform must be finite",
            });
        }
        Ok(Self {
            positions,
            mode: emitter.mode(),
        })
    }

    fn nearest(&self, listener: Vec3) -> usize {
        let mut nearest = 0;
        let mut distance = f32::INFINITY;
        for (index, position) in self.positions.iter().enumerate() {
            let candidate = position.distance_squared(listener);
            if candidate < distance {
                nearest = index;
                distance = candidate;
            }
        }
        nearest
    }

    pub fn nearest_position(&self, listener: Vec3) -> Vec3 {
        self.positions[self.nearest(listener)]
    }
}

impl<S: RoomSpace> RoomGraph<S> {
    fn emitter_path(
        &self,
        voice: Vec3,
        position: Vec3,
        listener: Vec3,
        settings: &AudioDiffractionSettings,
    ) -> Option<VoicePath> {
        let moved = position - voice;
        match self.path(S::from_vec3(position), S::from_vec3(listener), settings) {
            Some(route) => Some(VoicePath {
                offset: route.offset + moved,
                ..route
            }),
            None if moved == Vec3::ZERO => None,
            None => Some(VoicePath {
                gain: 1.0,
                offset: moved,
                ..Default::default()
            }),
        }
    }
}

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../../tests/spatial/emitters.rs"]
mod tests;

pub trait RoomGraphInternal: Sized {
    fn emitter_paths(
        &self,
        voice: Vec3,
        emitter: &VoiceEmitter,
        listeners: &ListenerSet,
        selection: AudioListenerSelection,
        settings: &AudioDiffractionSettings,
    ) -> VoicePaths;

    fn emitter_taps(
        &self,
        voice: Vec3,
        emitter: &VoiceEmitter,
        slot: usize,
        listener: Vec3,
        settings: &AudioDiffractionSettings,
        taps: &mut Vec<VoiceTap>,
    );
}

impl<S: RoomSpace> RoomGraphInternal for RoomGraph<S> {
    fn emitter_paths(
        &self,
        voice: Vec3,
        emitter: &VoiceEmitter,
        listeners: &ListenerSet,
        selection: AudioListenerSelection,
        settings: &AudioDiffractionSettings,
    ) -> VoicePaths {
        let mut paths = VoicePaths::default();
        for (index, listener) in listeners.iter() {
            if selection.mask & (1 << index) != 0 {
                let listener = listener.position;
                let position = emitter.nearest_position(listener.to_glam());
                paths.0[index] = self.emitter_path(voice, position, listener.to_glam(), settings);
            }
        }
        paths
    }

    fn emitter_taps(
        &self,
        voice: Vec3,
        emitter: &VoiceEmitter,
        slot: usize,
        listener: Vec3,
        settings: &AudioDiffractionSettings,
        taps: &mut Vec<VoiceTap>,
    ) {
        if emitter.mode != MultiPositionMode::MultiSource {
            return;
        }
        let nearest = emitter.nearest(listener);
        let others = emitter
            .positions
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != nearest);
        for (rank, (_, &position)) in others.enumerate() {
            let path = self
                .emitter_path(voice, position, listener, settings)
                .unwrap_or(VoicePath {
                    gain: 1.0,
                    ..Default::default()
                });
            if path.gain > 0.0 {
                taps.push(VoiceTap {
                    id: EMITTER_TAP | (slot as u32) << 12 | rank as u32,
                    listener: slot as u8,
                    path,
                    delay_frames: 0,
                });
            }
        }
    }
}

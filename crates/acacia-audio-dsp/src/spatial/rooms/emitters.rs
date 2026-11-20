//! Where a multi-position emitter puts its voice. A voice has one position of
//! its own, so every other place it sounds from is a path from there: the direct
//! path carries the position nearest each listener, and in multi-source mode one
//! undelayed tap carries each of the others.

use glam::{Quat, Vec3};

use super::RoomGraph;
use crate::spatial::paths::{VoicePath, VoicePaths, VoiceTap};
use crate::{
    AudioDiffractionSettings, ListenerSelection, ListenerSet, MultiPositionEmitter,
    MultiPositionMode,
};
use acacia_audio_core::AudioError;

/// Keeps these taps' names apart from the ones reflections use.
const EMITTER_TAP: u32 = 1 << 16;

/// An emitter's positions in world space, at least one of them.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceEmitter {
    positions: Box<[Vec3]>,
    mode: MultiPositionMode,
}

impl VoiceEmitter {
    /// `emitter` moved by its entity's transform. Scale does not apply.
    pub fn placed(
        emitter: &MultiPositionEmitter,
        translation: Vec3,
        rotation: Quat,
    ) -> Result<Self, AudioError> {
        emitter.validate()?;
        let positions: Box<[Vec3]> = emitter
            .positions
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
            mode: emitter.mode,
        })
    }

    /// Which position `listener` is closest to. A tie goes to the first.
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

impl RoomGraph {
    /// How a listener hears a voice at `voice` from `position`: moved there, and
    /// then along whatever route rooms give that place. `None` when that is the
    /// voice's own place and the listener's own space.
    fn emitter_path(
        &self,
        voice: Vec3,
        position: Vec3,
        listener: Vec3,
        settings: &AudioDiffractionSettings,
    ) -> Option<VoicePath> {
        let moved = position - voice;
        match self.path(position, listener, settings) {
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

#[cfg(test)]
#[path = "../../tests/spatial/emitters.rs"]
mod tests;

pub trait RoomGraphInternal: Sized {
    /// The direct path of a voice with an emitter: the position nearest each
    /// listener. The voice is ranked and its listener chosen from this path, so
    /// the loudest place decides whether the voice keeps its slot.
    fn emitter_paths(
        &self,
        voice: Vec3,
        emitter: &VoiceEmitter,
        listeners: &ListenerSet,
        selection: ListenerSelection,
        settings: &AudioDiffractionSettings,
    ) -> VoicePaths;

    /// The other positions a multi-source emitter adds for `slot`. A tap is named
    /// by its rank among them and not by its position, so when the nearest
    /// position changes hands no tap leaves or arrives: the sum stays at full
    /// level, with the same places in different roles.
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

impl RoomGraphInternal for RoomGraph {
    /// The direct path of a voice with an emitter: the position nearest each
    /// listener. The voice is ranked and its listener chosen from this path, so
    /// the loudest place decides whether the voice keeps its slot.
    fn emitter_paths(
        &self,
        voice: Vec3,
        emitter: &VoiceEmitter,
        listeners: &ListenerSet,
        selection: ListenerSelection,
        settings: &AudioDiffractionSettings,
    ) -> VoicePaths {
        let mut paths = VoicePaths::default();
        for (index, listener) in listeners.iter() {
            if selection.mask & (1 << index) != 0 {
                let listener = listener.state.position;
                let position = emitter.nearest_position(listener);
                paths.0[index] = self.emitter_path(voice, position, listener, settings);
            }
        }
        paths
    }

    /// The other positions a multi-source emitter adds for `slot`. A tap is named
    /// by its rank among them and not by its position, so when the nearest
    /// position changes hands no tap leaves or arrives: the sum stays at full
    /// level, with the same places in different roles.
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

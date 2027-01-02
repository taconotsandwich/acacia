use crate::SpatialParams;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod descriptors;

pub const MAX_LISTENERS: usize = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioListenerBlend {
    #[default]
    Nearest,
    Weighted,
}

/// Bit N selects listener slot N. An empty mask silences spatial playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioListenerSelection {
    pub mask: u8,
    pub blend: AudioListenerBlend,
}

impl AudioListenerSelection {
    /// Replaces [`Self::mask`].
    pub fn with_mask(mut self, mask: u8) -> Self {
        self.mask = mask;
        self
    }

    /// Replaces [`Self::blend`].
    pub fn with_blend(mut self, blend: AudioListenerBlend) -> Self {
        self.blend = blend;
        self
    }
}

impl Default for AudioListenerSelection {
    fn default() -> Self {
        Self {
            mask: u8::MAX,
            blend: AudioListenerBlend::Nearest,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioListener {
    pub position: Vector3,
    pub forward: Vector3,
    pub up: Vector3,
    pub velocity: Vector3,
    pub volume: f32,
    pub weight: f32,
    pub enabled: bool,
}

impl AudioListener {
    /// Replaces [`Self::position`].
    pub fn with_position(mut self, position: Vector3) -> Self {
        self.position = position;
        self
    }

    /// Replaces [`Self::forward`].
    pub fn with_forward(mut self, forward: Vector3) -> Self {
        self.forward = forward;
        self
    }

    /// Replaces [`Self::up`].
    pub fn with_up(mut self, up: Vector3) -> Self {
        self.up = up;
        self
    }

    /// Replaces [`Self::velocity`].
    pub fn with_velocity(mut self, velocity: Vector3) -> Self {
        self.velocity = velocity;
        self
    }

    /// Replaces [`Self::volume`].
    pub fn with_volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    /// Replaces [`Self::weight`].
    pub fn with_weight(mut self, weight: f32) -> Self {
        self.weight = weight;
        self
    }

    /// Replaces [`Self::enabled`].
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl Default for AudioListener {
    fn default() -> Self {
        Self {
            position: Vector3::ZERO,
            forward: Vector3::UNIT_Z,
            up: Vector3::UNIT_Y,
            velocity: Vector3::ZERO,
            volume: 1.0,
            weight: 1.0,
            enabled: true,
        }
    }
}

impl Validate for AudioListener {
    fn validate(&self) -> Result<(), AudioError> {
        let forward = self.forward.to_glam().as_dvec3().normalize_or_zero();
        let up = self.up.to_glam().as_dvec3().normalize_or_zero();
        if !self.position.is_finite()
            || !self.velocity.is_finite()
            || !self.forward.is_finite()
            || !self.up.is_finite()
            || forward.cross(up).length_squared() < 1e-12
            || !self.volume.is_finite()
            || self.volume < 0.0
            || !self.weight.is_finite()
            || self.weight < 0.0
        {
            return Err(invalid(
                "pose must be finite with nonparallel orientation axes; volume and weight must be finite and nonnegative",
            ));
        }
        Ok(())
    }
}

/// Eight stable slots, initially containing only listener zero at the origin.
/// Removing the last listener leaves spatial playback silent.
/// Per-listener zone evaluation dimension and layer filter stored alongside each listener slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ListenerZoneFilter {
    pub dimension: crate::AudioGeometryDimension,
    pub layers: acacia_zone::ZoneLayerMask,
}

impl ListenerZoneFilter {
    /// Replaces [`Self::dimension`].
    pub fn with_dimension(mut self, dimension: crate::AudioGeometryDimension) -> Self {
        self.dimension = dimension;
        self
    }

    /// Replaces [`Self::layers`].
    pub fn with_layers(mut self, layers: acacia_zone::ZoneLayerMask) -> Self {
        self.layers = layers;
        self
    }
}

impl Default for ListenerZoneFilter {
    fn default() -> Self {
        Self {
            #[cfg(all(feature = "dimension-2d", not(feature = "dimension-3d")))]
            dimension: crate::AudioGeometryDimension::TwoD,
            #[cfg(not(all(feature = "dimension-2d", not(feature = "dimension-3d"))))]
            dimension: crate::AudioGeometryDimension::ThreeD,
            layers: acacia_zone::ZoneLayerMask::ALL,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct ListenerSetWire {
    slots: [Option<AudioListener>; MAX_LISTENERS],
    zone_filters: [ListenerZoneFilter; MAX_LISTENERS],
}

impl Default for ListenerSetWire {
    fn default() -> Self {
        let mut slots = [None; MAX_LISTENERS];
        slots[0] = Some(AudioListener::default());
        Self {
            slots,
            zone_filters: [ListenerZoneFilter::default(); MAX_LISTENERS],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ListenerSetWire", into = "ListenerSetWire")]
pub struct ListenerSet {
    slots: [Option<AudioListener>; MAX_LISTENERS],
    zone_filters: [ListenerZoneFilter; MAX_LISTENERS],
}

impl Default for ListenerSet {
    fn default() -> Self {
        let mut slots = [None; MAX_LISTENERS];
        slots[0] = Some(AudioListener::default());
        Self {
            slots,
            zone_filters: [ListenerZoneFilter::default(); MAX_LISTENERS],
        }
    }
}

impl TryFrom<ListenerSetWire> for ListenerSet {
    type Error = AudioError;

    fn try_from(wire: ListenerSetWire) -> Result<Self, Self::Error> {
        for listener in wire.slots.iter().flatten() {
            listener.validate()?;
        }
        Ok(Self {
            slots: wire.slots,
            zone_filters: wire.zone_filters,
        })
    }
}

impl From<ListenerSet> for ListenerSetWire {
    fn from(listeners: ListenerSet) -> Self {
        Self {
            slots: listeners.slots,
            zone_filters: listeners.zone_filters,
        }
    }
}

impl TryFrom<[Option<AudioListener>; MAX_LISTENERS]> for ListenerSet {
    type Error = AudioError;

    fn try_from(slots: [Option<AudioListener>; MAX_LISTENERS]) -> Result<Self, Self::Error> {
        for listener in slots.iter().flatten() {
            listener.validate()?;
        }
        Ok(Self {
            slots,
            zone_filters: [ListenerZoneFilter::default(); MAX_LISTENERS],
        })
    }
}

impl From<ListenerSet> for [Option<AudioListener>; MAX_LISTENERS] {
    fn from(listeners: ListenerSet) -> Self {
        listeners.slots
    }
}

impl ListenerSet {
    pub fn get(&self, index: usize) -> Option<&AudioListener> {
        self.slots.get(index).and_then(Option::as_ref)
    }

    pub fn set(&mut self, index: usize, listener: Option<AudioListener>) -> Result<(), AudioError> {
        let slot = self
            .slots
            .get_mut(index)
            .ok_or_else(|| invalid("listener index must be in 0..8"))?;
        if let Some(listener) = listener {
            listener.validate()?;
        } else {
            self.zone_filters[index] = ListenerZoneFilter::default();
        }
        *slot = listener;
        Ok(())
    }

    pub fn zone_filter(&self, index: usize) -> ListenerZoneFilter {
        self.zone_filters.get(index).copied().unwrap_or_default()
    }

    pub fn set_zone_filter(&mut self, index: usize, filter: ListenerZoneFilter) -> Result<(), AudioError> {
        let slot = self
            .zone_filters
            .get_mut(index)
            .ok_or_else(|| invalid("listener index must be in 0..8"))?;
        *slot = filter;
        Ok(())
    }

    pub fn iter(&self) -> impl Iterator<Item = (usize, &AudioListener)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, listener)| listener.as_ref().map(|listener| (index, listener)))
    }

    /// Select by geometric distance or normalize positive listener weights.
    /// Equal distances choose the lowest slot, independent of insertion order.
    pub fn select(&self, selection: AudioListenerSelection, position: Vec3) -> ListenerMix<'_> {
        let mut weights = [0.0; MAX_LISTENERS];
        let mut distances = [0.0; MAX_LISTENERS];
        let mut nearest = None;
        let mut nearest_distance = f64::INFINITY;
        let mut total = 0.0;
        if position.is_finite() {
            for (index, listener) in self.iter() {
                if selection.mask & (1 << index) == 0 || !listener.enabled || listener.weight == 0.0 {
                    continue;
                }
                let distance = position.as_dvec3().distance(listener.position.to_glam().as_dvec3());
                distances[index] = distance;
                weights[index] = f64::from(listener.weight);
                total += weights[index];
                if distance < nearest_distance {
                    nearest = Some(index);
                    nearest_distance = distance;
                }
            }
        }
        match selection.blend {
            AudioListenerBlend::Nearest => {
                weights.fill(0.0);
                if let Some(index) = nearest {
                    weights[index] = 1.0;
                }
            }
            AudioListenerBlend::Weighted if total > 0.0 => {
                for weight in &mut weights {
                    *weight /= total;
                }
            }
            AudioListenerBlend::Weighted => {}
        }
        ListenerMix {
            listeners: self,
            weights,
            distances,
        }
    }
}

/// A borrowed selection with no heap storage. Each listener is spatialized
/// independently, then multiplied by its normalized weight and volume.
pub struct ListenerMix<'a> {
    listeners: &'a ListenerSet,
    weights: [f64; MAX_LISTENERS],
    distances: [f64; MAX_LISTENERS],
}

impl<'a> ListenerMix<'a> {
    pub fn iter(&self) -> impl Iterator<Item = (usize, &'a AudioListener, f32)> + '_ {
        self.listeners.iter().filter_map(|(index, listener)| {
            (self.weights[index] > 0.0).then_some((index, listener, self.weights[index] as f32))
        })
    }

    /// Weighted mean distance, or f32::MAX when no selected listener is active.
    pub fn distance(&self) -> f32 {
        if self.weights.iter().all(|weight| *weight == 0.0) {
            return f32::MAX;
        }
        finite_gain(self.weights.iter().zip(self.distances).map(|(w, d)| w * d).sum())
    }

    /// Sum of listener gains used by voice arbitration, before occlusion.
    pub fn gain(&self, spatial: &SpatialParams<impl AsRef<crate::AudioAttenuationMode>>) -> f32 {
        finite_gain(
            self.iter()
                .map(|(index, listener, _)| self.contribution(index, listener, spatial))
                .sum(),
        )
    }

    /// The loudest contribution controls Doppler and directional event inputs.
    /// Equal contributions choose the nearest listener, then the lowest slot.
    pub fn dominant(
        &self,
        spatial: &SpatialParams<impl AsRef<crate::AudioAttenuationMode>>,
    ) -> Option<(usize, &'a AudioListener)> {
        self.iter()
            .max_by(|(a, listener_a, _), (b, listener_b, _)| {
                self.contribution(*a, listener_a, spatial)
                    .total_cmp(&self.contribution(*b, listener_b, spatial))
                    .then_with(|| self.distances[*b].total_cmp(&self.distances[*a]))
                    .then_with(|| b.cmp(a))
            })
            .map(|(index, listener, _)| (index, listener))
    }

    fn contribution(
        &self,
        index: usize,
        listener: &AudioListener,
        spatial: &SpatialParams<impl AsRef<crate::AudioAttenuationMode>>,
    ) -> f64 {
        self.weights[index] * f64::from(listener.volume) * f64::from(listener_gain(listener, spatial))
    }
}

pub fn listener_gain(
    listener: &AudioListener,
    spatial: &SpatialParams<impl AsRef<crate::AudioAttenuationMode>>,
) -> f32 {
    let direction = listener.position.to_glam().as_dvec3() - spatial.position.as_dvec3();
    let distance = finite_gain(direction.length());
    crate::engine::attenuation_gain(
        spatial.attenuation_model.as_ref(),
        distance,
        spatial.min_distance,
        spatial.max_distance,
    ) * spatial.cone.map_or(1.0, |cone| {
        crate::engine::cone_gain(cone, direction.normalize_or_zero().as_vec3())
    })
}

fn finite_gain(value: f64) -> f32 {
    value.clamp(0.0, f64::from(f32::MAX)) as f32
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "listener",
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/spatial/listeners.rs"]
mod tests;

pub trait ListenerSelectionInternal: Sized {
    fn bits(self) -> u16;

    fn from_bits(bits: u16) -> Self;
}

impl ListenerSelectionInternal for AudioListenerSelection {
    fn bits(self) -> u16 {
        u16::from(self.mask) | ((self.blend as u16) << 8)
    }

    fn from_bits(bits: u16) -> Self {
        Self {
            mask: bits as u8,
            blend: if bits & 0x100 == 0 {
                AudioListenerBlend::Nearest
            } else {
                AudioListenerBlend::Weighted
            },
        }
    }
}

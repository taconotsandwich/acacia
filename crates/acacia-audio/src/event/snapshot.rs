use acacia_binary::{binary_value, Value};
use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

use crate::error::AudioError;

/// Mixer overrides applied while the snapshot is active. Bus volumes are dB
/// offsets keyed by bus path; effect parameters are absolute values keyed by
/// bus path, effect slot and parameter index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotData {
    pub name: String,
    pub priority: u8,
    #[serde(default)]
    pub bus_volumes: Vec<(String, f32)>,
    #[serde(default)]
    pub effect_params: Vec<(String, u8, u8, f32)>,
    #[serde(default)]
    pub fade_in_seconds: f32,
    #[serde(default)]
    pub fade_out_seconds: f32,
}

impl Resource for SnapshotData {}

impl Asset for SnapshotData {
    const TYPE_NAME: &'static str = "acacia.audio.audiosnapshot";
}

impl SnapshotData {
    /// Decode the binary value form and validate it.
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let snapshot: Self = acacia_binary::from_value(value)
            .map_err(|error| AudioError::InvalidEvent(error.to_string()))?;
        snapshot.validate()?;
        Ok(snapshot)
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        if self.name.is_empty() {
            return Err(AudioError::InvalidEvent(
                "name: must not be empty".to_string(),
            ));
        }
        validate_fade("fade_in_seconds", self.fade_in_seconds)?;
        validate_fade("fade_out_seconds", self.fade_out_seconds)?;
        for (index, (bus, volume_db)) in self.bus_volumes.iter().enumerate() {
            if bus.is_empty() {
                return Err(AudioError::InvalidEvent(format!(
                    "bus_volumes[{index}].0: bus path must not be empty"
                )));
            }
            if !volume_db.is_finite() {
                return Err(AudioError::InvalidEvent(format!(
                    "bus_volumes[{index}].1: {volume_db} must be finite"
                )));
            }
        }
        for (index, (bus, _, _, value)) in self.effect_params.iter().enumerate() {
            if bus.is_empty() {
                return Err(AudioError::InvalidEvent(format!(
                    "effect_params[{index}].0: bus path must not be empty"
                )));
            }
            if !value.is_finite() {
                return Err(AudioError::InvalidEvent(format!(
                    "effect_params[{index}].3: {value} must be finite"
                )));
            }
        }
        Ok(())
    }
}

fn validate_fade(field: &str, seconds: f32) -> Result<(), AudioError> {
    if !(seconds.is_finite() && seconds >= 0.0) {
        return Err(AudioError::InvalidEvent(format!(
            "{field}: {seconds} must be finite and non-negative"
        )));
    }
    Ok(())
}

/// A snapshot the game has activated. `weight` is its fade progress in
/// `0..=1`; `activated_at` is a monotonic activation counter that orders
/// snapshots of equal priority.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveSnapshot {
    pub name: String,
    pub weight: f32,
    pub activated_at: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BusVolumeMix {
    pub bus: String,
    pub volume_db: f32,
}

/// One blended effect parameter. The mixer applies it as
/// `effective = base + (value - base) * weight`, since only the mixer knows
/// the bus's own base value.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectParamMix {
    pub bus: String,
    pub slot: u8,
    pub index: u8,
    pub value: f32,
    pub weight: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BlendedMix {
    pub bus_volumes: Vec<BusVolumeMix>,
    pub effect_params: Vec<EffectParamMix>,
}

impl BlendedMix {
    fn set_volume(&mut self, bus: &str, volume_db: f32, weight: f32) {
        match self.bus_volumes.iter_mut().find(|entry| entry.bus == bus) {
            Some(entry) => entry.volume_db = volume_db * weight,
            None => self.bus_volumes.push(BusVolumeMix {
                bus: bus.to_string(),
                volume_db: volume_db * weight,
            }),
        }
    }

    fn set_effect_param(&mut self, bus: &str, slot: u8, index: u8, value: f32, weight: f32) {
        match self
            .effect_params
            .iter_mut()
            .find(|entry| entry.bus == bus && entry.slot == slot && entry.index == index)
        {
            Some(entry) => {
                entry.value = value;
                entry.weight = weight;
            }
            None => self.effect_params.push(EffectParamMix {
                bus: bus.to_string(),
                slot,
                index,
                value,
                weight,
            }),
        }
    }
}

/// Blend every active snapshot into one set of mixer overrides. Snapshots
/// apply in ascending priority, ties in activation order, so the highest
/// priority (or latest) snapshot replaces every lower-ranked value it
/// touches. Bus volumes blend from the 0 dB identity; effect parameters carry
/// the winning snapshot's weight for the mixer to blend against its base.
pub fn blend(active: &[ActiveSnapshot], snapshots: &[SnapshotData]) -> BlendedMix {
    let mut ordered: Vec<(&ActiveSnapshot, &SnapshotData)> = active
        .iter()
        .filter(|active| active.weight > 0.0)
        .filter_map(|active| {
            snapshots
                .iter()
                .find(|snapshot| snapshot.name == active.name)
                .map(|snapshot| (active, snapshot))
        })
        .collect();
    ordered.sort_by_key(|(active, snapshot)| (snapshot.priority, active.activated_at));

    let mut mix = BlendedMix::default();
    for (active, snapshot) in ordered {
        let weight = active.weight.min(1.0);
        for (bus, volume_db) in &snapshot.bus_volumes {
            mix.set_volume(bus, *volume_db, weight);
        }
        for (bus, slot, index, value) in &snapshot.effect_params {
            mix.set_effect_param(bus, *slot, *index, *value, weight);
        }
    }
    mix
}

pub struct AudioSnapshotLoader;

impl AssetLoader for AudioSnapshotLoader {
    type Asset = SnapshotData;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<SnapshotData, AssetError> {
        let value = binary_value::decode(bytes)?;
        SnapshotData::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["audiosnapshot"]
    }
}

#[cfg(test)]
#[path = "../tests/event/snapshot/mod.rs"]
mod tests;

use acacia_audio_core::engine::Validate;
use acacia_binary::binary_value;
use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

use acacia_audio_core::{SnapshotCover, error::AudioError};

/// Mixer overrides applied while the snapshot is active. Bus volumes are dB
/// offsets keyed by bus path; effect parameters are absolute values keyed by
/// bus path, effect slot and parameter index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AudioSnapshot {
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

impl AudioSnapshot {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            priority: 0,
            bus_volumes: Vec::new(),
            effect_params: Vec::new(),
            fade_in_seconds: 0.0,
            fade_out_seconds: 0.0,
        }
    }

    /// Replaces [`Self::priority`].
    pub fn with_priority(mut self, priority: u8) -> Self {
        self.priority = priority;
        self
    }

    /// Replaces [`Self::bus_volumes`].
    pub fn with_bus_volumes(mut self, bus_volumes: Vec<(String, f32)>) -> Self {
        self.bus_volumes = bus_volumes;
        self
    }

    /// Replaces [`Self::effect_params`].
    pub fn with_effect_params(mut self, effect_params: Vec<(String, u8, u8, f32)>) -> Self {
        self.effect_params = effect_params;
        self
    }

    /// Replaces [`Self::fade_in_seconds`].
    pub fn with_fade_in_seconds(mut self, fade_in_seconds: f32) -> Self {
        self.fade_in_seconds = fade_in_seconds;
        self
    }

    /// Replaces [`Self::fade_out_seconds`].
    pub fn with_fade_out_seconds(mut self, fade_out_seconds: f32) -> Self {
        self.fade_out_seconds = fade_out_seconds;
        self
    }
}

impl Resource for AudioSnapshot {}

impl Asset for AudioSnapshot {
    const TYPE_NAME: &'static str = "acacia.audio.audiosnapshot";
}

impl Validate for AudioSnapshot {
    fn validate(&self) -> Result<(), AudioError> {
        if self.name.is_empty() {
            return Err(AudioError::InvalidEvent("name: must not be empty".to_string()));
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

/// Blend every active snapshot into one set of mixer overrides, as the mixer
/// does. Snapshots rank by priority, ties by activation order, and lay from the
/// highest down: each takes its weight out of what the ones above it left, so a
/// partial snapshot leaves the rest to those below it. Bus volumes blend from
/// the 0 dB identity; an effect parameter carries how much of its base the
/// snapshots cover, for the mixer to blend against that base.
pub fn blend(active: &[ActiveSnapshot], snapshots: &[AudioSnapshot]) -> BlendedMix {
    let mut ranked: Vec<(&ActiveSnapshot, &AudioSnapshot)> = active
        .iter()
        .filter(|active| active.weight > 0.0)
        .filter_map(|active| {
            snapshots
                .iter()
                .find(|snapshot| snapshot.name == active.name)
                .map(|snapshot| (active, snapshot))
        })
        .collect();
    ranked.sort_by_key(|(active, snapshot)| (snapshot.priority, active.activated_at));
    // The highest first, each with the weight it lays.
    let ordered: Vec<(f32, &AudioSnapshot)> = ranked
        .iter()
        .rev()
        .map(|(active, snapshot)| (active.weight.min(1.0), *snapshot))
        .collect();

    let mut mix = BlendedMix::default();
    for (_, snapshot) in &ranked {
        for (bus, _) in &snapshot.bus_volumes {
            if mix.bus_volumes.iter().any(|entry| entry.bus == *bus) {
                continue;
            }
            // A snapshot naming one bus twice lays each entry, the last on top.
            let layers = ordered.iter().flat_map(|(weight, snapshot)| {
                snapshot
                    .bus_volumes
                    .iter()
                    .rev()
                    .filter(|(path, _)| path == bus)
                    .map(|(_, volume_db)| (*volume_db, *weight))
            });
            mix.bus_volumes.push(BusVolumeMix {
                bus: bus.clone(),
                volume_db: laid(layers).over(0.0),
            });
        }
        for (bus, slot, index, _) in &snapshot.effect_params {
            if mix
                .effect_params
                .iter()
                .any(|entry| entry.bus == *bus && entry.slot == *slot && entry.index == *index)
            {
                continue;
            }
            // A snapshot naming one parameter twice sets it once, by the last.
            let layers = ordered.iter().filter_map(|(weight, snapshot)| {
                snapshot
                    .effect_params
                    .iter()
                    .rev()
                    .find(|(path, effect, parameter, _)| path == bus && effect == slot && parameter == index)
                    .map(|(_, _, _, value)| (*value, *weight))
            });
            let cover = laid(layers);
            mix.effect_params.push(EffectParamMix {
                bus: bus.clone(),
                slot: *slot,
                index: *index,
                value: cover.over(0.0) / cover.covered(),
                weight: cover.covered(),
            });
        }
    }
    mix
}

/// `layers` of values and weights, the highest first, laid by the mixer's rule.
fn laid(layers: impl Iterator<Item = (f32, f32)>) -> SnapshotCover {
    let mut cover = SnapshotCover::default();
    for (value, weight) in layers {
        if !cover.lay(value, weight) {
            break;
        }
    }
    cover
}

pub struct AudioSnapshotLoader;

impl AssetLoader for AudioSnapshotLoader {
    type Asset = AudioSnapshot;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<AudioSnapshot, AssetError> {
        let value = binary_value::decode(bytes).map_err(acacia_loader::engine::asset_error_from_binary)?;
        crate::engine::snapshot_from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "../tests/event/snapshot/mod.rs"]
mod tests;

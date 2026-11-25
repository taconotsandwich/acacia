use super::snapshot_ramp::{SnapshotLayer, SnapshotMix, SnapshotRamp};
use crate::event::SnapshotData;
use acacia_audio_clock::Fade;
use acacia_audio_core::SnapshotCover;
use acacia_audio_core::memory::vector::DspVec;
use acacia_audio_core::{AudioError, AudioMemory};

use definition::Definition;

#[cfg(feature = "test-support")]
pub mod definition;
#[cfg(not(feature = "test-support"))]
mod definition;
#[cfg(feature = "test-support")]
pub mod registration;
#[cfg(not(feature = "test-support"))]
mod registration;
use std::sync::Arc;
test_access! {

struct SnapshotActivation {
#[cfg(feature="test-support")]
    pub data: Arc<Definition>,
#[cfg(not(feature="test-support"))]
    data: Arc<Definition>,
    manual: Option<SnapshotClaim>,
#[cfg(feature="test-support")]
    pub owners: DspVec<(acacia_audio_core::AudioEventId, SnapshotClaim)>,
#[cfg(not(feature="test-support"))]
    owners: DspVec<(acacia_audio_core::AudioEventId, SnapshotClaim)>,
    order: u64,
}
}

impl SnapshotActivation {
    fn claims(&self) -> impl Iterator<Item = &SnapshotClaim> {
        self.manual
            .iter()
            .chain(self.owners.iter().map(|(_, claim)| claim))
    }
    test_access! {

        fn weight(&self, sample: u64) -> f32 {
            self.claims()
                .map(|claim| claim.ramp.weight_at(sample))
                .fold(0.0, f32::max)
        }
    }

    fn audible(&self, sample: u64) -> bool {
        self.claims().any(|claim| claim.audible(sample))
    }
}
test_access! {

struct SnapshotClaim {
    held: bool,
    ramp: SnapshotRamp,
}
}

impl SnapshotClaim {
    fn new(
        from: f32,
        target: f32,
        start_at: acacia_audio_clock::ScheduledTime,
        rate: u32,
        fade: Fade,
    ) -> Self {
        Self {
            held: true,
            ramp: SnapshotRamp {
                from_weight: from,
                to_weight: target,
                start_at,
                duration_samples: (f64::from(fade.seconds) * f64::from(rate)).round() as u64,
                shape: fade.shape,
            },
        }
    }

    fn audible(&self, sample: u64) -> bool {
        self.ramp.to_weight > 0.0 || self.ramp.weight_at(sample) > 0.0
    }

    fn release(&mut self, sample: u64, rate: u32, fade: Fade) -> u64 {
        *self = Self::new(self.ramp.weight_at(sample), 0.0, sample.into(), rate, fade);
        self.held = false;
        if self.ramp.from_weight == 0.0 {
            sample
        } else {
            sample.saturating_add(self.ramp.duration_samples)
        }
    }
}

pub struct Snapshots {
    memory: AudioMemory,
    #[cfg(feature = "test-support")]
    pub definitions: DspVec<Arc<Definition>>,
    #[cfg(not(feature = "test-support"))]
    definitions: DspVec<Arc<Definition>>,
    #[cfg(feature = "test-support")]
    pub active: DspVec<SnapshotActivation>,
    #[cfg(not(feature = "test-support"))]
    active: DspVec<SnapshotActivation>,
    #[cfg(feature = "test-support")]
    pub next_order: u64,
    #[cfg(not(feature = "test-support"))]
    next_order: u64,
}

impl Snapshots {
    pub fn new(memory: AudioMemory) -> Self {
        Self {
            memory,
            definitions: DspVec::default(),
            active: DspVec::default(),
            next_order: 0,
        }
    }

    pub fn deactivate(
        &mut self,
        name: &str,
        sample: u64,
        rate: u32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let active = self
            .active
            .iter_mut()
            .find(|active| active.data.name == name)
            .ok_or_else(|| AudioError::InvalidEvent(format!("unknown active snapshot '{name}'")))?;
        if let Some(manual) = &mut active.manual {
            manual.release(sample, rate, fade);
        }
        Ok(())
    }

    pub fn release(
        &mut self,
        name: &str,
        owner: acacia_audio_core::AudioEventId,
        sample: u64,
        rate: u32,
        fade: Fade,
    ) -> Result<u64, AudioError> {
        let claim = self
            .active
            .iter_mut()
            .find(|active| active.data.name == name)
            .and_then(|active| active.owners.iter_mut().find(|(id, _)| *id == owner))
            .map(|(_, claim)| claim)
            .filter(|claim| claim.held)
            .ok_or_else(|| AudioError::InvalidEvent("snapshot owner is missing".into()))?;
        Ok(claim.release(sample, rate, fade))
    }

    pub fn set_intensity(
        &mut self,
        name: &str,
        owner: acacia_audio_core::AudioEventId,
        sample: u64,
        rate: u32,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let claim = self
            .active
            .iter_mut()
            .find(|active| active.data.name == name)
            .and_then(|active| active.owners.iter_mut().find(|(id, _)| *id == owner))
            .map(|(_, claim)| claim)
            .filter(|claim| claim.held)
            .ok_or_else(|| AudioError::InvalidEvent("snapshot owner is missing".into()))?;
        let start = if sample < claim.ramp.start_at.dsp_sample() {
            claim.ramp.start_at.clone()
        } else {
            sample.into()
        };
        *claim = SnapshotClaim::new(claim.ramp.weight_at(sample), intensity, start, rate, fade);
        Ok(())
    }

    /// How the layers that set one effect parameter cover its base, laid as in
    /// `SnapshotMix::gain_at`. A layer that does not set the parameter takes
    /// nothing, and `None` means no layer sets it.
    pub fn effect_value(
        &self,
        bus: &str,
        slot: usize,
        index: usize,
        sample: u64,
    ) -> Option<SnapshotCover> {
        let mut above = None;
        let mut cover: Option<SnapshotCover> = None;
        loop {
            let layer = self
                .active
                .iter()
                .filter_map(|active| {
                    let key = (active.data.priority, active.order);
                    if above.is_some_and(|above| key >= above) {
                        return None;
                    }
                    let weight = active.weight(sample);
                    if weight <= 0.0 {
                        return None;
                    }
                    let (_, _, _, value) = active.data.effect_params.iter().rev().find(
                        |(path, effect, parameter, _)| {
                            path == bus
                                && usize::from(*effect) == slot
                                && usize::from(*parameter) == index
                        },
                    )?;
                    Some((key, *value, weight.min(1.0)))
                })
                .max_by_key(|(key, _, _)| *key);
            let Some((key, value, weight)) = layer else {
                break;
            };
            above = Some(key);
            if !cover.get_or_insert_default().lay(value, weight) {
                break;
            }
        }
        cover
    }

    pub fn bus_mix(
        &self,
        bus: &str,
        sample: u64,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<SnapshotMix, AudioError> {
        let matching = || {
            self.active
                .iter()
                .filter(|active| active.audible(sample))
                .flat_map(|active| {
                    active
                        .data
                        .bus_volumes
                        .iter()
                        .enumerate()
                        .filter(move |(_, (path, _))| path == bus)
                        .map(move |(index, (_, db))| (active, index, *db))
                })
        };
        let mut entries = matching();
        let mut ordered = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            matching().count(),
            memory,
            |_| Ok(entries.next().expect("matching layer count")),
        )?;
        ordered.sort_unstable_by_key(|(active, index, _)| {
            (
                active.data.priority,
                active.order,
                &active.data.name,
                *index,
            )
        });
        if ordered.is_empty() {
            return Ok(SnapshotMix::default());
        }
        SnapshotMix::new(
            ordered.iter().map(|(active, _, db)| {
                let mut claims = active.claims().filter(|claim| claim.audible(sample));
                let count = active
                    .claims()
                    .filter(|claim| claim.audible(sample))
                    .count();
                SnapshotLayer::new(
                    *db,
                    (0..count)
                        .map(|_| Ok(claims.next().expect("audible claim count").ramp.clone())),
                    memory,
                )
            }),
            memory,
        )
    }

    pub fn retire_finished(&mut self, sample: u64) {
        self.active.retain(|active| {
            if active
                .manual
                .as_ref()
                .is_some_and(|claim| !claim.held && !claim.audible(sample))
            {
                active.manual = None;
            }
            active
                .owners
                .retain(|(_, claim)| claim.held || claim.audible(sample));
            active.manual.is_some() || !active.owners.is_empty()
        });
    }
}

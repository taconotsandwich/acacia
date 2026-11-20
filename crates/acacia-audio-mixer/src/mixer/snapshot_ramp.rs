use crate::clock::deadline::ScheduledTimeInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes, buffer::DspBuffer};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SnapshotRamp {
    pub from_weight: f32,
    pub to_weight: f32,
    pub start_at: crate::ScheduledTime,
    pub duration_samples: u64,
    pub shape: crate::FadeShape,
}

impl Default for SnapshotRamp {
    fn default() -> Self {
        Self {
            from_weight: 0.0,
            to_weight: 0.0,
            start_at: 0.into(),
            duration_samples: 0,
            shape: Default::default(),
        }
    }
}

impl SnapshotRamp {
    pub(crate) fn weight_at(&self, sample: u64) -> f32 {
        let start = self.start_at.dsp_sample();
        if sample < start {
            self.from_weight
        } else {
            let weight = if self.duration_samples == 0 {
                1.0
            } else {
                ((sample - start) as f64 / self.duration_samples as f64).min(1.0) as f32
            };
            self.from_weight + (self.to_weight - self.from_weight) * self.shape.sample(weight)
        }
    }
}

/// How snapshot layers mix one value, laid from the highest down. Each layer
/// takes its weight out of what the layers above it left, so a falling layer
/// under a rising one sums to a straight crossfade, and what no layer covers
/// keeps the base. The mixer and [`crate::blend`] both mix by this one rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotCover {
    /// Each layer's value times its share.
    sum: f32,
    /// What the layers so far leave to the base.
    remaining: f32,
}

impl Default for SnapshotCover {
    fn default() -> Self {
        Self {
            sum: 0.0,
            remaining: 1.0,
        }
    }
}

impl SnapshotCover {
    /// Lay the next layer down. False once nothing below it shows through.
    pub(crate) fn lay(&mut self, value: f32, weight: f32) -> bool {
        let share = weight.min(self.remaining);
        self.sum += value * share;
        self.remaining -= share;
        self.remaining > 0.0
    }

    /// The mixed value, `base` showing through what the layers leave.
    pub fn over(&self, base: f32) -> f32 {
        self.sum + base * self.remaining
    }

    /// How much of the base the layers replace.
    pub(crate) fn covered(&self) -> f32 {
        1.0 - self.remaining
    }
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct SnapshotLayer {
    pub volume_db: f32,
    #[serde(serialize_with = "serialize_ramps")]
    pub ramps: DspBuffer<SnapshotRamp>,
}

fn serialize_ramps<S: serde::Serializer>(
    ramps: &DspBuffer<SnapshotRamp>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serde::Serialize::serialize(&ramps[..], serializer)
}

impl SnapshotLayer {
    test_access! {
        pub(crate) fn new(
            volume_db: f32,
            mut ramps: impl ExactSizeIterator<Item = Result<SnapshotRamp, AudioError>>,
            memory: &AudioMemory,
        ) -> Result<Self, AudioError> {
            Ok(Self {
                volume_db,
                ramps: DspBuffer::try_from_fn(ramps.len(), memory, |_| {
                    ramps.next().expect("exact ramp count")
                })?,
            })
        }
    }
}

#[derive(Debug)]
struct Layers {
    values: DspBuffer<SnapshotLayer>,
    _storage: MemoryReservation,
}

#[derive(Debug, Clone, Default)]
pub struct SnapshotMix {
    layers: Option<Arc<Layers>>,
    pub(crate) enabled: bool,
}

impl PartialEq for SnapshotMix {
    fn eq(&self, other: &Self) -> bool {
        self.enabled == other.enabled && self.layers() == other.layers()
    }
}

impl serde::Serialize for SnapshotMix {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut output = serializer.serialize_struct("SnapshotMix", 2)?;
        output.serialize_field("layers", self.layers())?;
        output.serialize_field("enabled", &self.enabled)?;
        output.end()
    }
}

impl SnapshotMix {
    test_access! {
        pub(crate) fn new(
            mut layers: impl ExactSizeIterator<Item = Result<SnapshotLayer, AudioError>>,
            memory: &AudioMemory,
        ) -> Result<Self, AudioError> {
            let layers = if layers.len() == 0 {
                None
            } else {
                let storage = memory.reserve(
                    AudioMemoryCategory::Dsp,
                    arc_storage_bytes::<Layers>() as u64,
                )?;
                let values = DspBuffer::try_from_fn(layers.len(), memory, |_| {
                    layers.next().expect("exact layer count")
                })?;
                Some(Arc::new(Layers {
                    values,
                    _storage: storage,
                }))
            };
            Ok(Self {
                layers,
                enabled: true,
            })
        }
    }

    pub fn layers(&self) -> &[SnapshotLayer] {
        self.layers
            .as_ref()
            .map_or(&[], |layers| &layers.values[..])
    }
    test_access! {

        pub(crate) fn disable(&mut self) {
            self.enabled = false;
        }
    }

    pub(crate) fn valid(&self) -> bool {
        self.layers().iter().all(|layer| {
            layer.volume_db.is_finite()
                && layer.ramps.iter().all(|ramp| {
                    (0.0..=1.0).contains(&ramp.from_weight) && (0.0..=1.0).contains(&ramp.to_weight)
                })
        })
    }
    test_access! {

        pub(crate) fn gain_at(&self, sample: u64) -> f32 {
            if !self.enabled {
                return 1.0;
            }
            // Covered layers still advance. A delayed tempo command must not
            // retime their fades after the renderer has crossed the boundary.
            for ramp in self.layers().iter().flat_map(|layer| &layer.ramps) {
                if ramp.start_at.dsp_sample() <= sample {
                    ramp.start_at.trigger();
                }
            }
            // The uncovered rest stays at the 0 dB identity.
            let mut cover = SnapshotCover::default();
            for layer in self.layers().iter().rev() {
                let weight = layer
                    .ramps
                    .iter()
                    .map(|ramp| ramp.weight_at(sample))
                    .fold(0.0, f32::max);
                if !cover.lay(layer.volume_db, weight) {
                    break;
                }
            }
            let db = cover.over(0.0);
            if db == 0.0 {
                1.0
            } else {
                crate::config::db_to_linear(db)
            }
        }
    }
}

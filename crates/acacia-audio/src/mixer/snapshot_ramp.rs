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

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SnapshotLayer {
    pub volume_db: f32,
    pub ramps: Vec<SnapshotRamp>,
}

/// Prepared on the control thread, ordered by ascending snapshot priority.
/// Each layer owns its envelopes; replacing it defers reclamation off-thread.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct SnapshotMix {
    pub layers: Vec<SnapshotLayer>,
    pub(crate) enabled: bool,
}

impl SnapshotMix {
    pub(crate) fn new(layers: Vec<SnapshotLayer>) -> Self {
        Self {
            layers,
            enabled: true,
        }
    }

    pub(crate) fn disable(&mut self) {
        self.enabled = false;
    }

    pub(crate) fn valid(&self) -> bool {
        self.layers.iter().all(|layer| {
            layer.volume_db.is_finite()
                && layer.ramps.iter().all(|ramp| {
                    (0.0..=1.0).contains(&ramp.from_weight) && (0.0..=1.0).contains(&ramp.to_weight)
                })
        })
    }

    pub(crate) fn gain_at(&self, sample: u64) -> f32 {
        if !self.enabled {
            return 1.0;
        }
        // Covered layers still advance. A delayed tempo command must not
        // retime their fades after the renderer has crossed the boundary.
        for ramp in self.layers.iter().flat_map(|layer| &layer.ramps) {
            if ramp.start_at.dsp_sample() <= sample {
                ramp.start_at.trigger();
            }
        }
        for layer in self.layers.iter().rev() {
            let weight = layer
                .ramps
                .iter()
                .map(|ramp| ramp.weight_at(sample))
                .fold(0.0, f32::max);
            if weight > 0.0 {
                let db = layer.volume_db * weight;
                return if db == 0.0 {
                    1.0
                } else {
                    crate::config::db_to_linear(db)
                };
            }
        }
        1.0
    }
}

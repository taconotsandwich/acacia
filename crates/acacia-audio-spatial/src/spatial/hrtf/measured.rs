use super::{
    HrtfSpatializer,
    dataset::{HrtfDataset, direction},
};
use glam::Vec3;
use std::sync::Arc;
mod state;

#[derive(Debug)]
pub struct MeasuredHrtf {
    dataset: Arc<HrtfDataset>,
    filter: Box<[[f32; 2]]>,
    target: Box<[[f32; 2]]>,
    history: Box<[[f32; 2]]>,
    cursor: usize,
    direction: Option<Vec3>,
    transition: usize,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl MeasuredHrtf {
    /// The dataset must already match the output sample rate.
    pub fn new(dataset: Arc<HrtfDataset>) -> Result<Box<Self>, acacia_audio_core::AudioError> {
        let storage = dataset.storage.reserve_additional(
            (size_of::<Self>() + 3 * dataset.frames * size_of::<[f32; 2]>()) as u64,
        )?;
        let zeros = || vec![[0.0; 2]; dataset.frames].into_boxed_slice();
        Ok(Box::new(Self {
            filter: zeros(),
            target: zeros(),
            history: zeros(),
            dataset,
            cursor: 0,
            direction: None,
            transition: 0,
            _storage: storage,
        }))
    }
}

impl HrtfSpatializer for MeasuredHrtf {
    fn set_direction(&mut self, azimuth: f32, elevation: f32) {
        let azimuth = if azimuth.is_finite() { azimuth } else { 0.0 };
        let elevation = if elevation.is_finite() {
            elevation.clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2)
        } else {
            0.0
        };
        let direction = direction(azimuth, elevation);
        if self
            .direction
            .is_some_and(|old| old.distance_squared(direction) < 1e-12)
        {
            return;
        }
        let mut nearest = [(f32::INFINITY, 0); 3];
        for (index, response) in self.dataset.responses.iter().enumerate() {
            let distance = response.direction.distance_squared(direction);
            if let Some(slot) = nearest.iter().position(|(best, _)| distance < *best) {
                for next in (slot + 1..3).rev() {
                    nearest[next] = nearest[next - 1];
                }
                nearest[slot] = (distance, index);
            }
        }
        self.target.fill([0.0; 2]);
        if nearest[0].0 < 1e-10 {
            self.target
                .copy_from_slice(&self.dataset.responses[nearest[0].1].samples);
        } else {
            let sum: f32 = nearest.iter().map(|(distance, _)| distance.recip()).sum();
            for (distance, index) in nearest {
                let weight = distance.recip() / sum;
                for (target, sample) in self
                    .target
                    .iter_mut()
                    .zip(&self.dataset.responses[index].samples)
                {
                    for ear in 0..2 {
                        target[ear] += sample[ear] * weight;
                    }
                }
            }
        }
        if self.direction.is_none() {
            self.filter.copy_from_slice(&self.target);
        } else {
            self.transition = (self.dataset.sample_rate() as usize / 1000).max(1);
        }
        self.direction = Some(direction);
    }

    fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.history[self.cursor] = input;
        let mut output = [0.0; 2];
        for tap in 0..self.filter.len() {
            if self.transition > 0 {
                for ear in 0..2 {
                    self.filter[tap][ear] +=
                        (self.target[tap][ear] - self.filter[tap][ear]) / self.transition as f32;
                }
            }
            let input = self.history[(self.cursor + self.history.len() - tap) % self.history.len()];
            for ear in 0..2 {
                output[ear] += input[ear] * self.filter[tap][ear];
            }
        }
        self.transition = self.transition.saturating_sub(1);
        self.cursor = (self.cursor + 1) % self.history.len();
        output
    }
    fn reset(&mut self) {
        self.history.fill([0.0; 2]);
        self.cursor = 0;
        self.direction = None;
        self.transition = 0;
    }
    fn tail_frames(&self) -> usize {
        self.history.len().saturating_sub(1)
    }
    fn snapshot_size(&self) -> Result<usize, acacia_audio_effects::DspSnapshotError> {
        super::snapshot::size(super::Spatializer::Hrtf, self.snapshot_state())
    }
    fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, acacia_audio_effects::DspSnapshotError> {
        super::snapshot::write(super::Spatializer::Hrtf, self.snapshot_state(), output)
    }
    fn restore_snapshot(
        &mut self,
        input: &[u8],
    ) -> Result<(), acacia_audio_effects::DspSnapshotError> {
        self.restore_state(input)
    }
}

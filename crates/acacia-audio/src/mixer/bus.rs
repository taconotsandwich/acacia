use super::meter::BusMeter;
use crate::dsp::chain::EffectChain;
use crate::voice::fade::FadeState;
use crate::BusId;
use std::sync::Arc;

#[derive(Debug)]
pub struct Bus {
    pub id: BusId,
    pub name: String,
    pub parent: Option<BusId>,
    pub children: Vec<BusId>,
    pub volume: f32,
    pub(crate) fade: FadeState,
    pub(crate) snapshot: super::snapshot_ramp::SnapshotRamp,
    pub(crate) effects: EffectChain,
    pub meter: Arc<BusMeter>,
    pub(crate) duck_gain: f32,
    pub muted: bool,
    pub paused: bool,
    pub mix_buffer: Vec<f32>,
}

impl Bus {
    pub fn new(id: BusId, name: String, parent: Option<BusId>, buffer_size: usize) -> Self {
        Self {
            id,
            name,
            parent,
            children: Vec::new(),
            volume: 1.0,
            fade: FadeState::new_instant(1.0),
            snapshot: Default::default(),
            effects: EffectChain::default(),
            meter: Arc::new(BusMeter::default()),
            duck_gain: 1.0,
            muted: false,
            paused: false,
            mix_buffer: vec![0.0; buffer_size],
        }
    }

    /// Apply gain to the mix buffer in-place.
    pub fn apply_gain(&mut self, gain: f32) {
        for sample in &mut self.mix_buffer {
            *sample *= gain;
        }
    }

    /// Add samples from `source` into the mix buffer.
    pub fn mix_add(&mut self, source: &[f32]) {
        for (dst, src) in self.mix_buffer.iter_mut().zip(source.iter()) {
            *dst += *src;
        }
    }

    /// Zero-fill the mix buffer.
    pub fn clear_buffer(&mut self) {
        for sample in &mut self.mix_buffer {
            *sample = 0.0;
        }
    }
}

#[cfg(test)]
#[path = "../tests/mixer/bus/mod.rs"]
mod tests;

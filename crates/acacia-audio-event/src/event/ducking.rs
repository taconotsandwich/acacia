use super::{AudioEvents, EventInstance};
use acacia_audio_device::ConcurrencyPlayback;

pub(crate) use acacia_audio_mixer::event::ducking::DuckEnvelope;
pub use acacia_audio_mixer::event::ducking::{ConcurrencyDucking, DuckingMode};
impl EventInstance {
    pub(super) fn ducking_envelope(&self, sample: u64) -> DuckEnvelope {
        self.ducking
            .envelope
            .combine(self.inherited.ducking, sample)
    }
}

impl AudioEvents {
    pub(super) fn refresh_ducking(&mut self, sample: u64, rate: u32) {
        self.refresh_concurrency_members();
        let mut concurrency = self.concurrency.lock();
        let gains = concurrency.ducking_gains();
        for (id, groups) in gains {
            let ConcurrencyPlayback::Event(id) = id else {
                continue;
            };
            let Some(instance) = self.instances.get_mut(&id) else {
                continue;
            };
            instance.ducking.update(groups, sample, rate);
        }
    }
}

pub(crate) use acacia_audio_mixer::event::ducking::DuckingState;
